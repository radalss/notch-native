//! Halaman sisanya + dock scroll/All + Settings dedicated,
//! disamakan dengan preview notch-preview__5.html (17 halaman).
//! Semua data lokal di %APPDATA%\NotchNative\data.txt; API key
//! hanya di file itu, tidak pernah masuk backup/log.

use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyState, SetFocus};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

/* Toast aksi reminder (v0.5.31, ACC Aru): satu baris
   setinggi pill biasa (60 logis), maks 2 tombol + x.
   Feedback polos memakai action=None. */
#[derive(Clone)]
pub enum ToastAction {
    PomoFocusDone,
    PomoBreakDone,
    Water,
    Prayer(String, String), // nama, jam (snooze mengingatkan yang sama)
    Timer(f32),              // durasi asal untuk Restart
    Todo,
    Update(String),          // versi baru (sekali per versi)
}
impl ToastAction {
    pub fn labels(&self, todo_snooze: &str) -> Vec<String> {
        match self {
            ToastAction::PomoFocusDone =>
                vec!["Start break".into(), "Snooze 5 min".into()],
            ToastAction::PomoBreakDone =>
                vec!["Start focus".into(), "Snooze 5 min".into()],
            ToastAction::Water =>
                vec!["Drink now".into(), "Snooze 15 min".into()],
            ToastAction::Prayer(..) => vec!["Snooze 5 min".into()],
            ToastAction::Timer(_) =>
                vec!["Restart".into(), "Snooze 5 min".into()],
            ToastAction::Todo =>
                vec!["Open Todo".into(), format!("Snooze {todo_snooze} min")],
            ToastAction::Update(_) =>
                vec!["Open About".into(), "Later".into()],
        }
    }
    pub fn accent(&self) -> (f32, f32, f32) {
        match self {
            ToastAction::PomoFocusDone | ToastAction::PomoBreakDone =>
                (0.55, 0.36, 0.96),
            ToastAction::Water => PAGE_COLORS[2],
            ToastAction::Prayer(..) => PAGE_COLORS[7],
            ToastAction::Timer(_) => PAGE_COLORS[10],
            ToastAction::Todo => PAGE_COLORS[4],
            ToastAction::Update(_) => (0.04, 0.52, 1.00),
        }
    }
    pub fn same_kind(&self, other: &ToastAction) -> bool {
        matches!((self, other),
            (ToastAction::PomoFocusDone, ToastAction::PomoFocusDone)
            | (ToastAction::PomoBreakDone, ToastAction::PomoBreakDone)
            | (ToastAction::Water, ToastAction::Water)
            | (ToastAction::Prayer(..), ToastAction::Prayer(..))
            | (ToastAction::Timer(_), ToastAction::Timer(_))
            | (ToastAction::Todo, ToastAction::Todo)
            | (ToastAction::Update(_), ToastAction::Update(_)))
    }
}
#[derive(Clone)]
pub struct PillToast {
    pub title: String,
    pub body: String,
    pub until: u64,
    pub dur: u64,
    pub action: Option<ToastAction>,
}
pub struct QueuedToast {
    pub title: String,
    pub body: String,
    pub queued: u64,
    pub dur: u64,
    pub action: Option<ToastAction>,
}

pub struct AiOutcome {
    pub send_id: u64,
    pub ids: Vec<u64>,
    pub prompt: String,
    pub error_id: Option<u64>,
    pub result: std::result::Result<String, String>,
}
pub struct PendingAiSend {
    pub send_id: u64,
    pub ids: Vec<u64>,
    pub prompt: String,
    pub bubble: usize,
}
pub enum UpdateEvent {
    Checked(std::result::Result<crate::update::ReleaseInfo, String>, bool),
    Progress(u64, u64),
    Downloaded(std::result::Result<(String, String), String>),
}

pub struct Full {
    pub all_open: bool,
    pub dock_scroll: f32,
    pub mouse: (f32, f32),
    pub focus: &'static str,
    pub page_scroll: f32,
    pub needs_draw: bool,
    pub drag_start: (f32, f32, f32, bool),
    // Shelf / Clipboard / Notes
    pub shelf: Vec<String>,
    pub shelf_scroll: f32,
    pub shelf_confirm: bool, // konfirmasi Clear/Cancel di dalam kotak
    pub shelf_drag_over: bool, // drag-over OLE eksternal aktif
    pub drop_route: u8, // 0 none, 1 Shelf, 2 Ask AI, 3 OCR
    pub drop_count: usize, // jumlah file drag eksternal (0 = belum tahu)
    pub drop_probe: bool, // tombol kiri turun di atas pill: hit-test HTCLIENT supaya OLE menemukan drop target walau click-through
    pub shelf_success_at: u64, // pulse hijau sukses drop
    pub shelf_new_at: u64, // drop-in baris baru (stagger 70ms)
    pub shelf_new_count: usize,
    pub shelf_ghosts: Vec<(String, u64, f32)>, // vacuum hapus: path, mulai, y asal
    pub shelf_clear_at: Option<u64>, // vacuum clear-all berurutan
    pub shelf_drag_idx: Option<usize>, // baris kandidat/aktif drag-out OLE
    pub shelf_ole_started: bool, // DoDragDrop modal sedang jalan
    pub pill_toast: Option<PillToast>, // toast pill idle aktif (reminder/feedback/Shelf)
    pub pill_toast_queue: Vec<QueuedToast>, // antre toast pill
    pub swipe_acc: f32, // akumulasi swipe dua jari horizontal
    pub swipe_until: u64, // cooldown ganti halaman via swipe
    // Ghost vacuum hapus/clear-all: label, x, y, w, h, target x/y, mulai
    pub ghosts: Vec<(String, f32, f32, f32, f32, f32, f32, u64)>,
    pub clip: Vec<(bool, String)>,
    pub clip_search: String,
    pub last_clip: String,
    pub notes: Vec<String>,
    pub note_idx: usize,
    pub note_caret: usize, // byte offset kursor editor Quick Notes
    pub note_anchor: usize, // byte offset awal seleksi (== caret: tidak ada seleksi)
    pub note_undo: Vec<(Vec<String>, usize, usize, usize)>,
    pub note_redo: Vec<(Vec<String>, usize, usize, usize)>,
    pub note_typing_at: u64, // coalesce undo ketik beruntun
    // Timer
    pub timer_total: f32,
    pub timer_left: f32,
    pub timer_running: bool,
    pub timer_custom: String,
    // Calendar
    pub cal_url: String,
    pub cal_events: Vec<(i64, String)>,
    pub cal_status: String,
    pub cal_rx: Receiver<std::result::Result<Vec<(i64, String)>, String>>,
    pub cal_tx: Sender<std::result::Result<Vec<(i64, String)>, String>>,
    // Weather / Prayer
    pub weather: Option<(f32, f32, f32, i32)>,
    pub weather_state: &'static str,
    pub weather_rx: Receiver<Option<(f32, f32, f32, i32)>>,
    pub weather_tx: Sender<Option<(f32, f32, f32, i32)>>,
    pub weather_at: u64,
    pub weather_loading: bool,
    pub weather_fail_at: u64,
    pub prayer: Vec<(String, String)>,
    pub prayer_rx: Receiver<Vec<(String, String)>>,
    pub prayer_tx: Sender<Vec<(String, String)>>,
    pub prayer_at: u64,
    // Ask AI / Translate / OCR
    pub ai_provider: usize,
    pub ai_model: String,
    pub ai_key: String,
    pub ai_input: String,
    pub ai_msgs: Vec<(bool, String)>,
    pub ai_busy: bool,
    pub ai_chat: bool,
    pub ai_key_open: bool, // baris key tersembunyi, toggle tombol Key
    pub ai_attach: Vec<crate::attachments::AiAttachment>, // tray multi-lampiran
    pub ai_attach_scroll: f32,
    pub ai_attach_next_id: u64,
    pub ai_send_next_id: u64,
    pub ai_pending: Option<PendingAiSend>,
    pub ai_failed_bubble: Option<usize>,
    pub ai_copied_until: u64, // feedback Copy -> Copied
    pub ai_tr_pending: bool, // hasil translate masuk chat
    pub ai_rx: Receiver<AiOutcome>,
    pub ai_tx: Sender<AiOutcome>,
    pub tr_from: String, // kode bahasa / "auto"
    pub tr_to: String,
    pub tr_recent: Vec<String>,
    pub tr_in: String,
    pub tr_out: String,
    pub tr_in_reading: String,
    pub tr_out_reading: String,
    pub tr_kana: String,
    pub tr_simplified: String,
    pub tr_traditional: String,
    pub tr_detected: String,
    pub tr_status: String,
    pub tr_reading_stale: bool,
    pub tr_picker: u8, // 0 tertutup, 1 source, 2 target
    pub tr_search: String,
    pub tr_search_caret: usize,
    pub tr_search_anchor: usize,
    pub tr_picker_scroll: f32,
    pub tr_picker_highlight: usize,
    pub tr_picker_pending: String,
    pub tr_in_scroll: f32,
    pub tr_out_scroll: f32,
    pub tr_busy: bool,
    pub tr_rx: Receiver<std::result::Result<crate::translate::TranslateOutcome, String>>,
    pub tr_tx: Sender<std::result::Result<crate::translate::TranslateOutcome, String>>,
    pub ocr_text: String,
    pub ocr_status: String,
    // Todo input + kalender 3 kolom preview
    pub todo_input: String,
    pub todo_selected: i64, // tanggal terpilih (hari epoch), 0=belum init
    pub todo_cal_ym: (i64, i64), // bulan tampil kalender
    pub todo_cal_min: bool, // kalender minimize -> rail 44 (persisten)
    pub todo_week: bool, // Week/Month toggle
    pub todo_adding: bool, // baris input inline Add
    pub todo_edit: Option<usize>, // indeks global tugas diedit inline
    pub todo_confirm: Option<usize>, // konfirmasi hapus inline
    pub todo_remind_at: u64,
    pub last_bright: i32,
    pub last_bright_ddc: i32,
    pub last_bright_lcd: i32,
    pub last_bright_wmi: i32,
    pub bright_poll_at: u64,
    pub vol_hud_suppress_until: u64, // device connect: HUD volume efek samping endpoint switch ditahan
    pub last_lang: u32,
    pub last_wifi: String,
    pub todo_sel: Option<usize>, // tugas terpilih (tombol Edit Task)
    // Settings: toggle bool + nilai string, default extras off
    pub set: HashMap<String, bool>,
    pub val: HashMap<String, String>,
    pub settings_menu: usize,
    pub settings_hwnd: isize,
    pub settings_scroll: f32,
    pub settings_drag: Option<(i32, i32, i32, i32)>,
    pub settings_mouse: (f32, f32), // hover sidebar/titlebar Settings
    // Toast generik (cat reminder) + HUD
    pub toast_msg: Option<PillToast>, // toast di dalam panel terbuka
    pub hud: Option<(String, f32, u64)>,
    pub hud_pending: Option<(String, f32, u64)>, // HUD antre saat panel terbuka/toast aktif (label, frac, queued_at)
    pub hud_disp: f32, // nilai bar HUD yang digambar, dianimasikan ke target (preview transition width .18s ease-out)
    pub last_vol: f32,
    pub caps: bool,
    pub clip_poll_at: u64,
    pub backup_done_day: String,
    pub ocr_pending: bool,
    pub pupil: (f32, f32), // offset pupil kucing mengikuti kursor (lerp)
    pub reminder_at: u64,
    pub prev_pomo_focus: bool,
    pub pomo_extra_focus: bool, // snooze fokus ekstra: sesi tidak nambah lagi
    pub water_snooze_at: u64,   // 0 = tidak ada snooze Water pending
    pub prayer_snooze: Option<(u64, String, String)>, // (due, nama, jam)
    pub todo_snooze_at: u64,    // 0 = tidak ada snooze Todo pending
    pub pomo_anim_at: u64, // klik Pause/Start terakhir (animasi morph)
    pub pomo_anim_from_running: bool,
    pub toggle_anim: Option<(u64, u64, bool)>, // (hash key, mulai, ke on) knob geser
    pub shortcut_down: bool,
    // Auto-update (GitHub releases resmi saja)
    pub update_release: Option<crate::update::ReleaseInfo>,
    pub update_status: String,
    pub update_checking: bool,
    pub update_downloading: bool,
    pub update_progress: f32, // 0..1, -1 = ukuran belum tahu
    pub update_downloaded: Option<String>, // path installer terverifikasi
    pub update_rx: Receiver<UpdateEvent>,
    pub update_tx: Sender<UpdateEvent>,
    pub update_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub update_next_check: u64, // tick cek otomatis berikutnya
}

pub const PROVIDERS: [&str; 4] = ["Gemini", "OpenAI", "Claude", "Ollama"];
pub const DEFAULT_MODELS: [&str; 4] = [
    "gemini-3.5-flash-lite",
    "gpt-4o-mini",
    "claude-3-5-haiku-latest",
    "llama3.2",
];
pub const MODELS: [[&str; 3]; 4] = [
    ["gemini-3.5-flash-lite", "gemini-2.5-flash", "gemini-2.5-pro"],
    ["gpt-4o-mini", "gpt-4o", "gpt-4.1-mini"],
    ["claude-3-5-haiku-latest", "claude-sonnet-4", "claude-opus-4"],
    ["llama3.2", "llama3.1", "qwen2.5"],
];
fn data_path() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&base).join("NotchNative").join("data.txt")
}

// Folder backup: custom pilihan user, default Documents\Notch Island Backups.
pub fn backup_dir_path(custom: &str) -> std::path::PathBuf {
    if !custom.trim().is_empty() {
        return std::path::PathBuf::from(custom.trim());
    }
    let docs = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&docs).join("Documents").join("Notch Island Backups")
}

impl Full {
    pub fn load() -> Full {
        let (cal_tx, cal_rx) = channel();
        let (weather_tx, weather_rx) = channel();
        let (prayer_tx, prayer_rx) = channel();
        let (ai_tx, ai_rx) = channel();
        let (tr_tx, tr_rx) = channel();
        let (update_tx, update_rx) = channel();
        let mut f = Full {
            all_open: false, dock_scroll: 0.0, mouse: (-1.0, -1.0),
            focus: "", page_scroll: 0.0, needs_draw: false,
            drag_start: (0.0, 0.0, 0.0, false),
            shelf: Vec::new(), shelf_scroll: 0.0, shelf_confirm: false,
            shelf_drag_over: false, drop_route: 0, drop_count: 0,
            drop_probe: false, shelf_success_at: 0, shelf_new_at: 0,
            shelf_new_count: 0, shelf_ghosts: Vec::new(), shelf_clear_at: None,
            shelf_drag_idx: None, shelf_ole_started: false, pill_toast: None,
            pill_toast_queue: Vec::new(),
            swipe_acc: 0.0, swipe_until: 0, ghosts: Vec::new(),
            clip: Vec::new(), clip_search: String::new(),
            last_clip: String::new(),
            notes: vec![String::new()], note_idx: 0, note_caret: 0, note_anchor: 0,
            note_undo: Vec::new(), note_redo: Vec::new(), note_typing_at: 0,
            timer_total: 300.0, timer_left: 300.0, timer_running: false,
            timer_custom: String::new(),
            cal_url: String::new(), cal_events: Vec::new(),
            cal_status: "No Google sign-in: paste your calendar's secret iCal address, or import an .ics file. Stored only on this PC.".into(),
            cal_rx, cal_tx,
            weather: None, weather_state: "Loading…",
            weather_rx, weather_tx, weather_at: 0,
            weather_loading: false, weather_fail_at: 0,
            prayer: Vec::new(), prayer_rx, prayer_tx, prayer_at: 0,
            ai_provider: 0, ai_model: DEFAULT_MODELS[0].into(),
            ai_key: String::new(), ai_input: String::new(),
            ai_msgs: Vec::new(), ai_busy: false, ai_chat: false,
            ai_key_open: false, ai_attach: Vec::new(),
            ai_attach_scroll: 0.0, ai_attach_next_id: 1,
            ai_send_next_id: 1, ai_pending: None, ai_failed_bubble: None,
            ai_copied_until: 0,
            ai_tr_pending: false,
            ai_rx, ai_tx,
            tr_from: "id".into(), tr_to: "en".into(),
            tr_recent: vec!["id".into(), "en".into(), "ja".into(), "ar".into()],
            tr_in: String::new(), tr_out: String::new(),
            tr_in_reading: String::new(), tr_out_reading: String::new(),
            tr_kana: String::new(), tr_simplified: String::new(),
            tr_traditional: String::new(), tr_detected: String::new(),
            tr_status: String::new(), tr_reading_stale: false,
            tr_picker: 0, tr_search: String::new(),
            tr_search_caret: 0, tr_search_anchor: 0,
            tr_picker_scroll: 0.0, tr_picker_highlight: 0,
            tr_picker_pending: String::new(),
            tr_in_scroll: 0.0, tr_out_scroll: 0.0,
            tr_busy: false, tr_rx, tr_tx,
            ocr_text: String::new(),
            ocr_status: "On-device OCR with Windows. The image stays on this PC.".into(),
            todo_input: String::new(), todo_selected: 0, todo_cal_ym: (0, 0),
            todo_cal_min: false, todo_week: false, todo_adding: false,
            todo_edit: None, todo_confirm: None, todo_remind_at: 0, last_bright: -1, last_bright_ddc: -1, last_bright_lcd: -1, last_bright_wmi: -1, bright_poll_at: 0, vol_hud_suppress_until: 0, last_lang: 0, last_wifi: String::new(), todo_sel: None,
            set: HashMap::new(), val: HashMap::new(),
            settings_menu: 0, settings_hwnd: 0, settings_scroll: 0.0,
            settings_drag: None, settings_mouse: (-1.0, -1.0),
            toast_msg: None, hud: None, hud_pending: None, hud_disp: 0.0, last_vol: -1.0, caps: false,
            clip_poll_at: 0, backup_done_day: String::new(),
            ocr_pending: false, pupil: (0.0, 0.0), reminder_at: 0, prev_pomo_focus: true, pomo_extra_focus: false,
            water_snooze_at: 0, prayer_snooze: None, todo_snooze_at: 0,
            pomo_anim_at: 0, pomo_anim_from_running: false, toggle_anim: None,
            shortcut_down: false,
            update_release: None,
            update_status: "Not checked yet.".into(),
            update_checking: false, update_downloading: false,
            update_progress: 0.0, update_downloaded: None,
            update_rx, update_tx,
            update_cancel: std::sync::Arc::new(
                std::sync::atomic::AtomicBool::new(false)),
            update_next_check: 0,
        };
        // Default fresh install: extras/reminder off (aturan Aru).
        for (k, v) in [
            ("mascot", true), ("hideFullscreen", true), ("todayPage", true),
            ("dailyBackup", true), ("pageIcons", true),
            ("equalizer", true), ("showLyrics", true),
            ("datetime", true), ("batteryPct", true),
            ("lyricPill", true), ("albumArtPill", true),
            ("todoShowDone", true), ("aiKeepHistory", true),
            ("shelfRemember", true), ("notificationsPage", true),
            // Gate baru untuk perilaku yang sudah jalan: default
            // on supaya pilihan tersimpan tidak berubah diam-diam.
            ("windowsToast", true), ("notifPreview", true),
            ("trReading", true),
            ("fullscreen", true), ("autoUpdate", true),
        ] {
            f.set.insert(k.into(), v);
        }
        for (k, v) in [
            ("waterGoal", "1500"), ("pomoFocus", "25"), ("pomoBreak", "5"),
            ("widgetLeft", "weather"), ("widgetRight", "week"),
            ("tempUnit", "c"), ("prayerCity", "Pringsewu"),
            ("countdownLabel", "Ramadan"), ("countdownDate", "2026-02-18"),
            ("displayMode", "standard"), ("appearance", "classic"),
            ("notchSize", "auto"), ("ringMode", "auto"),
            ("layerMode", "clickthrough"), ("openMode", "hover"),
            ("notchStyle", "classic"), ("animSpeed", "normal"),
            ("accent", "pink"), ("catFur", "black"),
            ("catEyes", "white"), ("catAccessory", "none"),
            ("catSize", "100"), ("lyricOffset", "0.3"),
            ("idleCatMode", "off"), ("minimalStyle", "cat"),
            ("todoSnooze", "5"), ("weekStart", "monday"),
            ("todoDefaultView", "month"),
            ("prayerLocation", "indonesia"), ("shelfClick", "open"),
            ("backupDir", ""), ("trJapaneseScript", "mixed"),
        ] {
            f.val.insert(k.into(), v.into());
        }
        if let Ok(text) = std::fs::read_to_string(data_path()) {
            for line in text.lines() {
                let Some((k, v)) = line.split_once('=') else { continue };
                let v = unesc_field(v);
                match k {
                    "shelf" => f.shelf.push(v),
                    "clip" => {
                        let (p, t) = v.split_once('|').unwrap_or(("0", &v));
                        f.clip.push((p == "1", t.to_string()));
                    }
                    "note" => {
                        if f.notes.len() == 1 && f.notes[0].is_empty() {
                            f.notes[0] = v;
                        } else {
                            f.notes.push(v);
                        }
                    }
                    "cal_url" => f.cal_url = v,
                    "cal_event" => {
                        if let Some((t, title)) = v.split_once('|') {
                            f.cal_events.push((t.parse().unwrap_or(0), title.to_string()));
                        }
                    }
                    "ai_provider" => f.ai_provider = v.parse().unwrap_or(0).min(3),
                    "ai_model" => f.ai_model = if v == "gemini-2.0-flash" || v == "gemini-2.5-flash" { DEFAULT_MODELS[0].into() } else { v },
                    "ai_key" => f.ai_key = v,
                    // Migrasi indeks lama 0..7 -> kode bahasa;
                    // kunci kode baru di bawah menimpa bila ada.
                    "tr_from" => f.tr_from =
                        crate::translate::legacy_language_code(
                            v.parse().unwrap_or(0)).into(),
                    "tr_to" => f.tr_to =
                        crate::translate::legacy_language_code(
                            v.parse().unwrap_or(1)).into(),
                    "tr_from_code" => {
                        if let Some(l) = crate::translate::language(&v) {
                            f.tr_from = l.code.into();
                        }
                    }
                    "tr_to_code" => {
                        if let Some(l) = crate::translate::language(&v) {
                            if l.code != "auto" { f.tr_to = l.code.into(); }
                        }
                    }
                    "tr_recent" => {
                        f.tr_recent = v.split(',')
                            .filter_map(|c| crate::translate::language(c))
                            .filter(|l| l.code != "auto")
                            .map(|l| l.code.to_string())
                            .collect();
                        f.tr_recent.dedup();
                        f.tr_recent.truncate(6);
                    }
                    "timer_total" => {
                        f.timer_total = v.parse().unwrap_or(300.0);
                        f.timer_left = f.timer_total;
                    }
                    "backup_day" => f.backup_done_day = v,
                    _ => {
                        if let Some(k2) = k.strip_prefix("set_") {
                            f.set.insert(k2.into(), v == "1");
                        } else if let Some(k2) = k.strip_prefix("val_") {
                            f.val.insert(k2.into(), v);
                        }
                    }
                }
            }
        }
        f.todo_cal_min = f.on("todoCalMin");
        f.todo_week = f.value("todoDefaultView") == "week";
        if f.on("shelfStartEmpty") || !f.on("shelfRemember") {
            f.shelf.clear();
        }
        f.shelf.truncate(30);
        // Installer update yang sudah terunduh+terverifikasi
        // sesi lalu: tawarkan lagi di About bila masih lebih
        // baru dan file-nya masih ada (tidak pernah auto-jalan).
        {
            let ver = f.value("updateDownloadedVersion");
            let path = f.value("updateDownloadedPath");
            if crate::update::is_newer(&ver, crate::VERSION)
                && std::path::Path::new(&path).is_file() {
                f.update_status = format!(
                    "Update v{ver} downloaded and verified. Ready to install.");
                f.update_downloaded = Some(path);
            }
        }
        f
    }

    pub fn save(&self) {
        let path = data_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut out = String::new();
        if self.on("shelfRemember") {
            for p in &self.shelf {
                out += &format!("shelf={}\n", esc_field(p));
            }
        }
        for (p, t) in self.clip.iter().take(60) {
            out += &format!("clip={}\n", esc_field(&format!("{}|{}", if *p { 1 } else { 0 }, t)));
        }
        for n in &self.notes {
            out += &format!("note={}\n", esc_field(n));
        }
        out += &format!("cal_url={}\n", esc_field(&self.cal_url));
        for (t, title) in &self.cal_events {
            out += &format!("cal_event={}\n", esc_field(&format!("{t}|{title}")));
        }
        out += &format!("ai_provider={}\nai_model={}\nai_key={}\n",
            self.ai_provider, esc_field(&self.ai_model), esc_field(&self.ai_key));
        // Indeks legacy ditulis juga supaya downgrade tidak
        // kehilangan pasangan bahasa lama yang masih dikenal.
        let legacy_idx = |code: &str| (0..8usize)
            .find(|&i| crate::translate::legacy_language_code(i) == code)
            .unwrap_or(0);
        out += &format!(
            "tr_from={}\ntr_to={}\ntr_from_code={}\ntr_to_code={}\ntr_recent={}\ntimer_total={}\nbackup_day={}\n",
            legacy_idx(&self.tr_from), legacy_idx(&self.tr_to),
            esc_field(&self.tr_from), esc_field(&self.tr_to),
            esc_field(&self.tr_recent.join(",")),
            self.timer_total, self.backup_done_day);
        for (k, v) in &self.set {
            out += &format!("set_{k}={}\n", if *v { 1 } else { 0 });
        }
        for (k, v) in &self.val {
            out += &format!("val_{k}={}\n", esc_field(v));
        }
        let _ = std::fs::write(path, out);
    }

    pub fn on(&self, key: &str) -> bool {
        self.set.get(key).copied().unwrap_or(false)
    }
    pub fn value(&self, key: &str) -> String {
        self.val.get(key).cloned().unwrap_or_default()
    }
}

/* ---- clipboard Win32 (teks) ---- */
pub fn clip_get() -> Option<String> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut out = None;
        if let Ok(h) = GetClipboardData(13) {
            // CF_UNICODETEXT = 13
            let ptr = GlobalLock(HGLOBAL(h.0));
            if !ptr.is_null() {
                let mut len = 0usize;
                while *(ptr as *const u16).add(len) != 0 && len < 200_000 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr as *const u16, len);
                out = Some(String::from_utf16_lossy(slice));
                let _ = GlobalUnlock(HGLOBAL(h.0));
            }
        }
        let _ = CloseClipboard();
        out.filter(|t| !t.trim().is_empty())
    }
}

pub fn clip_set(text: &str) {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let ptr = GlobalLock(h);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(13, Some(HANDLE(h.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/* ---- HTTPS POST (Ask AI / Translate), WinHTTP native ---- */
pub fn https_post(host: &str, path: &str, headers: &str, body: &str) -> Option<String> {
    use windows::Win32::Networking::WinHttp::*;
    unsafe {
        let session = WinHttpOpen(w!("NotchNative/0.1"),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, None, None, 0);
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 8000, 8000, 8000, 30000);
        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        let mut out = None;
        if !conn.is_null() {
            let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let req = WinHttpOpenRequest(conn, w!("POST"), PCWSTR(path_w.as_ptr()),
                None, None, std::ptr::null(), WINHTTP_FLAG_SECURE);
            if !req.is_null() {
                let headers_w: Vec<u16> = headers.encode_utf16().collect();
                let sent = WinHttpSendRequest(req, Some(&headers_w),
                    Some(body.as_ptr() as *const std::ffi::c_void),
                    body.len() as u32, body.len() as u32, 0);
                if sent.is_ok() && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok() {
                    let mut bytes: Vec<u8> = Vec::new();
                    loop {
                        let mut avail = 0u32;
                        if !WinHttpQueryDataAvailable(req, &mut avail).is_ok() || avail == 0 {
                            break;
                        }
                        let mut buf = vec![0u8; avail as usize];
                        let mut read = 0u32;
                        if !WinHttpReadData(req, buf.as_mut_ptr() as *mut std::ffi::c_void,
                            avail, &mut read).is_ok() || read == 0 {
                            break;
                        }
                        buf.truncate(read as usize);
                        bytes.extend_from_slice(&buf);
                        if bytes.len() > 2_000_000 {
                            break;
                        }
                    }
                    if !bytes.is_empty() {
                        out = Some(String::from_utf8_lossy(&bytes).into_owned());
                    }
                }
                let _ = WinHttpCloseHandle(req);
            }
            let _ = WinHttpCloseHandle(conn);
        }
        let _ = WinHttpCloseHandle(session);
        out
    }
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out
}

pub fn json_num(json: &str, key: &str) -> Option<f64> {
    /* Lewati kemunculan yang nilainya bukan angka: Open-Meteo
       menaruh "current_units":{"temperature_2m":"°C",...} SEBELUM
       "current":{"temperature_2m":24.3,...}, jadi kemunculan
       pertama gagal parse dan cuaca selalu "Could not load"
       (v0.4.2). Cari terus sampai ketemu nilai numerik. */
    let pat = format!("\"{key}\":");
    let mut from = 0usize;
    while let Some(pos) = json[from..].find(&pat) {
        let start = from + pos + pat.len();
        let rest = json[start..].trim_start();
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .unwrap_or(rest.len());
        if end > 0 {
            if let Ok(v) = rest[..end].parse::<f64>() {
                return Some(v);
            }
        }
        from = start;
    }
    None
}

pub fn today_ymd() -> (i64, i64, i64, u16, u16) {
    let lt = unsafe { GetLocalTime() };
    (lt.wYear as i64, lt.wMonth as i64, lt.wDay as i64, lt.wHour, lt.wMinute)
}

pub fn now_tick() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

/* Brightness persis WebView (lib.rs brightness_ddc +
   brightness_panel): DDC/CI monitor eksternal, fallback
   IOCTL panel laptop \\.\LCD. Bug v0.5.5: kode IOCTL
   0x00230494 itu QUERY_SUPPORTED_BRIGHTNESS (daftar level
   yang didukung, bukan nilai sekarang) jadi nilai yang
   dibaca konstan dan HUD tidak pernah terpicu; yang benar
   IOCTL_VIDEO_GET_DISPLAY_BRIGHTNESS 0x0023049C. Cabang
   awal dxva2 juga dulu return None tanpa fallback LCD. */
#[allow(dead_code)]
pub fn brightness_pct() -> Option<i32> {
    brightness_ddc().or_else(brightness_lcd)
}
/* Diagnostik brightness: baca DUA sumber. Di panel laptop
   internal GetMonitorBrightness (DDC) bisa sukses tapi
   mengembalikan nilai konstan, sehingga or_else tidak
   pernah sampai ke LCD dan HUD tidak pernah terpicu
   (laporan Aru v0.5.7: HUD Windows muncul, pill tidak).
   Poll memantau perubahan di sumber mana pun. */
pub fn brightness_diag() -> (Option<i32>, Option<i32>) {
    (brightness_ddc(), brightness_lcd())
}
fn brightness_ddc() -> Option<i32> {
    use windows::Win32::Devices::Display::*;
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 },
                                   MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut count).is_err()
            || count == 0 { return None; }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(mon, &mut mons).is_err() {
            return None;
        }
        let mut result = None;
        for m in &mons {
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(m.hPhysicalMonitor,
                                    &mut min, &mut cur, &mut max) != 0
                && max > min {
                result = Some((((cur - min) as f32 / (max - min) as f32)
                               * 100.0).round() as i32);
                break;
            }
        }
        let _ = DestroyPhysicalMonitors(&mons);
        result
    }
}
/* Panel laptop internal via IOCTL_VIDEO_GET_DISPLAY_
   BRIGHTNESS ke \\.\LCD, persis WebView: akses
   GENERIC_READ|GENERIC_WRITE, DISPLAY_BRIGHTNESS
   { policy, ac, dc }, policy 1 = DC selain itu AC. */
pub fn brightness_lcd() -> Option<i32> {
    use windows::Win32::Storage::FileSystem::*;
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::w;
    unsafe {
        let h = CreateFileW(w!("\\\\.\\LCD"),
            0x80000000u32 | 0x40000000u32, // GENERIC_READ|WRITE
            FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let mut buf = [0u8; 3];
        let mut ret = 0u32;
        // IOCTL_VIDEO_GET_DISPLAY_BRIGHTNESS
        let ok = DeviceIoControl(h, 0x0023049C, None, 0,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void), 3,
            Some(&mut ret), None);
        let _ = CloseHandle(h);
        if ok.is_err() || ret < 3 { return None; }
        let v = if buf[0] == 1 { buf[2] } else { buf[1] };
        Some((v as i32).clamp(0, 100))
    }
}

/* Brightness panel internal via WMI WmiMonitorBrightness
   (root\WMI, CurrentBrightness) — sumber yang sama dengan
   slider brightness Windows. DDC (GetMonitorBrightness) di
   panel internal bisa sukses tapi konstan, dan IOCTL
   \\.\LCD di sebagian laptop modern gagal/konstan; dua
   sumber itu sudah dibaca sejak v0.5.8 dan HUD tetap tidak
   terpicu di PC Aru, jadi WMI jadi sumber ketiga.
   Koneksi IWbemServices dibuka sekali per thread poll dan
   dipakai ulang (buka-tutup tiap poll bikin WmiPrvSE churn). */
pub struct BrightWmi {
    svc: windows::Win32::System::Wmi::IWbemServices,
}
impl BrightWmi {
    pub fn connect() -> Option<Self> {
        use windows::core::BSTR;
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoSetProxyBlanket,
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
            EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
        };
        use windows::Win32::System::Rpc::RPC_C_AUTHN_WINNT;
        use windows::Win32::System::Wmi::{IWbemLocator, WbemLocator};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let loc: IWbemLocator =
                CoCreateInstance(&WbemLocator, None,
                                 CLSCTX_INPROC_SERVER).ok()?;
            let svc = loc.ConnectServer(
                &BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(),
                &BSTR::new(), 0, &BSTR::new(), None).ok()?;
            let _ = CoSetProxyBlanket(
                &svc, RPC_C_AUTHN_WINNT, 0, None,
                RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
                None, EOAC_NONE);
            Some(Self { svc })
        }
    }
    pub fn read(&self) -> Option<i32> {
        use windows::core::{BSTR, PCWSTR};
        use windows::Win32::System::Variant::{VariantClear, VARIANT};
        use windows::Win32::System::Wmi::{
            WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
        };
        unsafe {
            let en = self.svc.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT CurrentBrightness FROM \
                             WmiMonitorBrightness WHERE Active = TRUE"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None).ok()?;
            let mut objs: [Option<windows::Win32::System::Wmi::IWbemClassObject>; 1] =
                [None];
            let mut returned = 0u32;
            let hr = en.Next(2000, &mut objs, &mut returned);
            if hr.is_err() || returned == 0 { return None; }
            let obj = objs[0].take()?;
            let name: Vec<u16> = "CurrentBrightness".encode_utf16()
                .chain([0]).collect();
            let mut val = VARIANT::default();
            let got = obj.Get(PCWSTR(name.as_ptr()), 0, &mut val,
                              None, None);
            let out = if got.is_ok() {
                // CurrentBrightness VT_UI1 (BYTE 0..100)
                let v = val.Anonymous.Anonymous.Anonymous.bVal;
                Some((v as i32).clamp(0, 100))
            } else { None };
            let _ = VariantClear(&mut val);
            out
        }
    }
}
/* Poll brightness di thread latar: GetMonitorBrightness
   (DDC/CI) bisa memblokir ratusan ms di panel internal dan
   query WMI juga tidak murah — dua-duanya tidak boleh di
   thread UI. Hasil disimpan atomic; full_step tinggal baca.
   Thread hanya membaca bila toggle hudBrightness on
   (BRIGHT_WATCH), selain itu tidur. */
pub static BRIGHT_WATCH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub static BRIGHT_DDC: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(-1);
pub static BRIGHT_LCD: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(-1);
pub static BRIGHT_WMI: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(-1);
pub static BRIGHT_SEQ: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
pub fn ensure_bright_thread() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) { return; }
    std::thread::spawn(|| {
        let mut wmi: Option<BrightWmi> = None;
        let mut wmi_retry_at = 0u64;
        loop {
            if !BRIGHT_WATCH.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(400));
                continue;
            }
            if wmi.is_none() && now_tick() >= wmi_retry_at {
                wmi = BrightWmi::connect();
                if wmi.is_none() { wmi_retry_at = now_tick() + 10_000; }
            }
            let w = wmi.as_ref().and_then(|x| x.read());
            if w.is_none() && wmi.is_some() {
                // Koneksi basi (WmiPrvSE restart dsb): sambung ulang.
                wmi = None;
                wmi_retry_at = now_tick() + 2_000;
            }
            BRIGHT_WMI.store(w.unwrap_or(-1), Ordering::Relaxed);
            BRIGHT_LCD.store(brightness_lcd().unwrap_or(-1),
                             Ordering::Relaxed);
            BRIGHT_DDC.store(brightness_ddc().unwrap_or(-1),
                             Ordering::Relaxed);
            BRIGHT_SEQ.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
}

/* Wi-Fi terhubung? Cek status adapter 802.11 saja, TANPA
   Wlan API/SSID: di Windows 11 query SSID dihitung akses
   lokasi dan polling-nya menyalakan indikator tray terus. */
pub fn wifi_connected() -> bool {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    unsafe {
        let mut size = 16_384u32;
        let mut buf = vec![0u8; size as usize];
        let mut rc = GetAdaptersAddresses(0, GAA_FLAG_SKIP_ANYCAST
            | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
            None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut size);
        if rc == 111 && size > 0 { // ERROR_BUFFER_OVERFLOW
            buf = vec![0u8; size as usize];
            rc = GetAdaptersAddresses(0, GAA_FLAG_SKIP_ANYCAST
                | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size);
        }
        if rc != 0 { return false; }
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            // IfType 71 = IEEE 802.11 (Wi-Fi)
            if (*cur).IfType == 71 && (*cur).OperStatus == IfOperStatusUp {
                return true;
            }
            cur = (*cur).Next;
        }
        false
    }
}
pub fn beep() {
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::Beep(880, 180);
    }
}

/* ================= UI helpers + dock + All pages ================= */

pub const GREY: (f32, f32, f32) = (0.56, 0.56, 0.58);
pub const CARD: (f32, f32, f32) = (0.12, 0.12, 0.13);

impl State {
    pub fn txt(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool,
               c: (f32, f32, f32), a: f32) {
        self.text(s, x, y, w, size, bold, color(c.0, c.1, c.2, a),
                  DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    pub fn txt_c(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool,
                 c: (f32, f32, f32), a: f32) {
        self.text(s, x, y, w, size, bold, color(c.0, c.1, c.2, a),
                  DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    pub fn txt_r(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool,
                 c: (f32, f32, f32), a: f32) {
        self.text(s, x, y, w, size, bold, color(c.0, c.1, c.2, a),
                  DWRITE_TEXT_ALIGNMENT_TRAILING);
    }
    pub fn card(&self, x: f32, y: f32, w: f32, h: f32, a: f32) {
        self.rrect(x, y, w, h, 18.0, color(CARD.0, CARD.1, CARD.2, a));
    }
    pub fn btn(&self, label: &str, x: f32, y: f32, w: f32, h: f32,
               bg: (f32, f32, f32), fg: (f32, f32, f32), a: f32) {
        self.pressable(x, y, w, h, h / 2.0, bg);
        self.rrect(x, y, w, h, h / 2.0, color(bg.0, bg.1, bg.2, a));
        self.txt_c(label, x, y + h / 2.0 - 8.0, w, 13.0, true, fg, a);
    }
    // Pill dengan icon vektor 16px (glyph ⊕/✎ di font terlalu kecil).
    // kind: 0 = lingkaran+plus, 1 = pensil. text_w perkiraan lebar label 13px bold.
    pub fn btn_icon(&self, kind: u8, label: &str, text_w: f32, x: f32, y: f32,
                    w: f32, h: f32, bg: (f32, f32, f32),
                    fg: (f32, f32, f32), a: f32) {
        self.pressable(x, y, w, h, h / 2.0, bg);
        self.rrect(x, y, w, h, h / 2.0, color(bg.0, bg.1, bg.2, a));
        let total = 16.0 + 6.0 + text_w;
        let ix = x + (w - total) / 2.0;
        let cy = y + h / 2.0;
        let c = color(fg.0, fg.1, fg.2, a);
        if kind == 0 {
            self.circle(ix + 8.0, cy, 8.0, c, false);
            self.rrect(ix + 4.0, cy - 0.9, 8.0, 1.8, 0.9, c);
            self.rrect(ix + 7.1, cy - 4.0, 1.8, 8.0, 0.9, c);
        } else {
            self.txt_c("✎", ix - 2.0, cy - 10.0, 20.0, 17.0, false, fg, a);
        }
        self.txt(label, ix + 22.0, cy - 8.0, text_w + 4.0, 13.0, true, fg, a);
    }
    pub fn toggle_key_hash(key: &str) -> u64 {
        key.bytes().fold(0xcbf29ce484222325u64,
            |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
    }
    /* Posisi knob + progres on (0..1) switch: geser halus
       ±anim_dur dari sisi lama ke sisi baru, bukan lompat. */
    pub fn toggle_knob(&self, key: &str, off_x: f32, on_x: f32,
                       on: bool) -> (f32, f32) {
        let target = if on { 1.0 } else { 0.0 };
        if let Some((hash, started, to_on)) = self.full.toggle_anim {
            if hash == Self::toggle_key_hash(key) && to_on == on {
                let age = now_tick().saturating_sub(started);
                let dur = self.anim_dur_ms();
                if age < dur {
                    let u = age as f32 / dur as f32;
                    let e = 1.0 - (1.0 - u).powi(3);
                    let from = 1.0 - target;
                    let prog = from + (target - from) * e;
                    return (off_x + (on_x - off_x) * prog, prog);
                }
            }
        }
        (if on { on_x } else { off_x }, target)
    }
    pub fn input_box(&self, value: &str, placeholder: &str, field: &str,
                     x: f32, y: f32, w: f32, h: f32, a: f32) {
        self.input_box_r(value, placeholder, field, x, y, w, h, 12.0, a);
    }
    pub fn input_box_r(&self, value: &str, placeholder: &str, field: &str,
                     x: f32, y: f32, w: f32, h: f32, radius: f32, a: f32) {
        let focused = self.full.focus == field;
        self.rrect(x, y, w, h, radius, color(0.11, 0.11, 0.12, a));
        if focused {
            self.rrect(x, y, w, h, radius, color(1.0, 1.0, 1.0, a * 0.06));
        }
        let shown = if value.is_empty() { placeholder } else { value };
        let c = if value.is_empty() { GREY } else { (1.0, 1.0, 1.0) };
        // Tampilkan ekor teks bila panjang (kursor di akhir).
        let mut s = shown.to_string();
        while self.measure_text(&s, 13.5, false) > w - 24.0 && s.chars().count() > 4 {
            s = s.chars().skip(1).collect();
        }
        self.txt(&s, x + 12.0, y + h / 2.0 - 9.0, w - 20.0, 13.5, false, c, a);
        if focused {
            let cx = x + 12.0 + self.measure_text(&s, 13.5, false) + 2.0;
            if (now_tick() / 530) % 2 == 0 {
                self.line(cx, y + 8.0, cx, y + h - 8.0, 1.6, color(1.0, 1.0, 1.0, a));
            }
        }
    }
    pub fn focus_field(&mut self, field: &'static str) {
        self.full.focus = field;
        self.full.needs_draw = true;
        unsafe {
            let hwnd = HWND(self.main_hwnd as *mut std::ffi::c_void);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
    }
    pub fn visible_pages(&self) -> Vec<usize> {
        (0..16usize).filter(|&i| match i {
            14 => self.full.on("todayPage"),
            15 => self.full.on("notificationsPage"),
            _ => true,
        }).collect()
    }
    pub fn goto(&mut self, page: usize) {
        if page == 16 {
            self.open_settings();
            return;
        }
        if page != 13 && self.full.tr_picker != 0 {
            self.tr_close_picker();
        }
        if page != self.page {
            if page == 5 {
                /* Klik Ask AI dari dock/All: panel menyusut ke
                   pill 720x78, kursor masih di area panel lama
                   (dock/grid di bawah) -> terbaca hover-keluar dan
                   pill langsung nutup. Tahan terbuka selama kursor
                   di area lama; lepas saat masuk pill / keluar. */
                self.hover_hold_w = self.w.max(720.0);
                self.hover_hold_h = self.h.max(FULL_H);
            }
            if page == 5 && self.page != 16 {
                self.ai_return_page = Some(self.page);
            }
            // Transisi crossfade+slide arah dock (preview):
            // simpan halaman lama + arah dari posisi dock.
            // Dari All pages grid: halaman baru animasi masuk
            // saja (grid bukan halaman yang di-crossfade).
            self.prev_page = if self.full.all_open { None }
                             else { Some(self.page) };
            self.page_dir = if page > self.page { 1.0 } else { -1.0 };
            self.page = page;
            self.page_t = 0.0;
            self.notif_full = false;
            self.page_full = false;
            self.full.page_scroll = 0.0;
            self.full.focus = "";
            if page == 5 {
                // Masuk Ask AI selalu mulai dari pill (preview);
                // riwayat chat tetap ada, tinggal klik expand.
                self.full.ai_chat = false;
            }
            self.ensure_data();
        }
        self.full.all_open = false;
    }

    /* Dock sama preview: All kiri, panah, tengah scroll (label
       hover di bawah ikon), Settings pinned kanan. */
    pub fn dock_geom(&self, x: f32, w: f32, h: f32) -> (f32, f32, f32) {
        let dock_w = 472.0f32.min(w - 16.0);
        (x + (w - dock_w) / 2.0, h - 64.0, dock_w)
    }
    pub fn draw_dock(&mut self, x: f32, w: f32, h: f32, a: f32) {
        let (dx, dy, dock_w) = self.dock_geom(x, w, h);
        self.rrect(dx, dy, dock_w, 58.0, 29.0, color(0.11, 0.11, 0.12, a));
        let (mx, my) = self.full.mouse;
        let hover = |cx: f32| (mx - cx).abs() < 27.0 && my >= dy && my <= dy + 58.0;
        // All pages (grid 3x3)
        let all_cx = dx + 37.0;
        self.pressable(all_cx - 27.0, dy + 3.0, 54.0, 52.0, 16.0,
                       (1.0, 1.0, 1.0));
        let all_c = if self.full.all_open { page_color(0, a) }
                    else if hover(all_cx) { color(1.0, 1.0, 1.0, a) }
                    else { color(0.78, 0.78, 0.80, a) };
        for r in 0..3 {
            for c in 0..3 {
                self.rrect(all_cx - 8.0 + c as f32 * 6.5,
                           dy + 12.0 + r as f32 * 6.5, 4.5, 4.5, 1.2, all_c);
            }
        }
        if hover(all_cx) || self.full.all_open {
            // Label di dalam dock (v0.4.2): ikon naik, label di
            // dy+32..47, jauh dari tepi bawah panel (h-6).
            self.txt_c("All", all_cx - 27.0, dy + 32.0, 54.0, 9.5, true,
                       (all_c.r, all_c.g, all_c.b), a);
        }
        // Panah scroll persis preview .dock-arrow: tombol
        // 22x46 radius 14, bg putih 5% (hover 13%), chevron
        // SVG 15px path m14.5 5.5-6 6.5 6 6.5 (viewBox 24,
        // stroke 2.2 round) -> offset dari tengah tombol:
        // ujung (+-1.6, +-4.1), titik (-+2.2, 0), stroke 1.4.
        for (cx, dir) in [(dx + 81.0, -1.0f32), (dx + dock_w - 112.0, 1.0)] {
            let hov = hover(cx);
            self.rrect(cx - 11.0, dy + 6.0, 22.0, 46.0, 14.0,
                       color(1.0, 1.0, 1.0, a * if hov { 0.13 } else { 0.05 }));
            let c = if hov { color(1.0, 1.0, 1.0, a) }
                    else { color(0.655, 0.655, 0.682, a) }; // #a7a7ad
            let (ex, tx) = (cx - dir * 1.6, cx + dir * 2.2);
            self.line(ex, dy + 24.9, tx, dy + 29.0, 1.4, c);
            self.line(tx, dy + 29.0, ex, dy + 33.1, 1.4, c);
            // Ujung round seperti stroke-linecap preview.
            for (px, py) in [(ex, dy + 24.9), (tx, dy + 29.0), (ex, dy + 33.1)] {
                self.circle(px, py, 0.7, c, true);
            }
        }
        // Tengah scroll: halaman 0..15 (Settings pinned kanan)
        let view_x = dx + 98.0;
        let view_w = dock_w - 227.0;
        let slot = 62.0f32;
        let pages = self.visible_pages();
        let total = pages.len() as f32 * slot;
        let max_scroll = (total - view_w).max(0.0);
        self.full.dock_scroll = self.full.dock_scroll.clamp(0.0, max_scroll);
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(view_x, dy, view_w, 58.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        for (slot_i, &i) in pages.iter().enumerate() {
            let cx = view_x + slot_i as f32 * slot + slot / 2.0 - self.full.dock_scroll;
            if cx < view_x - slot || cx > view_x + view_w + slot {
                continue;
            }
            self.pressable(cx - 27.0, dy + 3.0, 54.0, 52.0, 16.0,
                           PAGE_COLORS[i]);
            let active = i == self.page && !self.full.all_open;
            let hov = hover(cx) && mx >= view_x && mx <= view_x + view_w;
            // Warna ikon/label dock bertransisi selama crossfade
            // halaman (preview: transition color .2s): halaman
            // baru abu->warna page, halaman lama warna->abu.
            let grey = color(0.78, 0.78, 0.80, a);
            let transitioning = self.prev_page.is_some()
                && self.page_t < 1.0 && !self.full.all_open;
            let e = self.page_ease();
            let c = if transitioning && active {
                        mix_color(grey, page_color(i, a), e)
                    } else if transitioning
                        && self.prev_page == Some(i) {
                        mix_color(page_color(i, a), grey, e)
                    } else if active { page_color(i, a) }
                    else if hov { color(1.0, 1.0, 1.0, a) }
                    else { grey };
            let was_prev = transitioning && self.prev_page == Some(i);
            let iy = if hov || active || was_prev { dy + 15.0 }
                     else { dy + 20.0 };
            if self.full.on("pageIcons") {
                self.dock_icon(i, cx, iy, c);
            }
            if !self.full.on("pageIcons") || hov || active || was_prev {
                // Label terpusat persis di bawah ikon (cx).
                // Clamp hanya selebar teks aslinya supaya tidak
                // kepotong clip di tepi area scroll — clamp kotak
                // 80px menggeser label Music 9px dari ikonnya.
                let half = self.measure_text(PAGES[i], 9.5, true) / 2.0;
                let center = cx.clamp(view_x + half,
                                      (view_x + view_w - half).max(view_x + half));
                self.txt_c(PAGES[i], center - 40.0, dy + 32.0, 80.0, 9.5, true,
                           (c.r, c.g, c.b), a);
            }
        }
        unsafe { self.rt.PopAxisAlignedClip(); }
        // Separator + Settings pinned
        self.line(dx + dock_w - 68.0, dy + 14.0, dx + dock_w - 68.0, dy + 44.0,
                  1.0, color(1.0, 1.0, 1.0, a * 0.14));
        let set_cx = dx + dock_w - 37.0;
        self.pressable(set_cx - 27.0, dy + 3.0, 54.0, 52.0, 16.0,
                       PAGE_COLORS[16]);
        let sc = if hover(set_cx) { page_color(16, a) }
                 else { color(0.78, 0.78, 0.80, a) };
        self.dock_icon(16, set_cx, if hover(set_cx) { dy + 15.0 } else { dy + 20.0 }, sc);
        if hover(set_cx) {
            // Terpusat persis di bawah ikon Settings; teksnya
            // cukup sempit untuk tetap di dalam dock.
            self.txt_c("Settings", set_cx - 40.0, dy + 32.0, 80.0, 9.5, true,
                       (sc.r, sc.g, sc.b), a);
        }
    }
    pub fn dock_click(&mut self, cx: f32, cy: f32) -> bool {
        let x = (WIN_W as f32 - self.w) / 2.0;
        let (dx, dy, dock_w) = self.dock_geom(x, self.w, self.h);
        if cy < dy || cy > dy + 58.0 || cx < dx || cx > dx + dock_w {
            return false;
        }
        if cx < dx + 64.0 {
            self.full.all_open = !self.full.all_open;
            return true;
        }
        if cx > dx + dock_w - 64.0 {
            self.open_settings();
            return true;
        }
        if cx < dx + 98.0 {
            self.full.dock_scroll = (self.full.dock_scroll - 186.0).max(0.0);
            return true;
        }
        if cx > dx + dock_w - 129.0 {
            self.full.dock_scroll += 186.0;
            return true;
        }
        // Klik vs drag scroll dock
        self.drag = Drag::DockScroll;
        self.full.drag_start = (cx, cy, self.full.dock_scroll, false);
        true
    }
    /* All pages sama preview: grid x22 y44 636x242, tile
       100.17x76 gap7 radius16, ikon 30 di tile+14, label 11px
       di tile+49 terpusat persis di bawah ikon. Baris terakhir
       (5 tile) digeser setengah pitch supaya simetris kiri-kanan
       (preview rata kiri, Aru minta simetris). */
    fn all_tile_xy(&self, x: f32, w: f32, i: usize) -> (f32, f32, f32, f32) {
        let cols = 6usize;
        let gap = 7.0;
        let grid_w = w - 44.0;
        let tile_w = (grid_w - gap * (cols - 1) as f32) / cols as f32;
        let tile_h = 76.0;
        let row = i / cols;
        let col = i % cols;
        let total_tiles = self.visible_pages().len() + 1;
        let row_items = if row == total_tiles / 6 && total_tiles % 6 != 0 {
            total_tiles % 6
        } else { 6 };
        let row_w = row_items as f32 * tile_w + (row_items - 1) as f32 * gap;
        let start_x = x + (w - row_w) / 2.0;
        (start_x + col as f32 * (tile_w + gap),
         44.0 + row as f32 * (tile_h + gap), tile_w, tile_h)
    }
    pub fn draw_all_pages(&mut self, x: f32, w: f32, a: f32) {
        self.txt("All pages", x + 22.0, 16.0, 160.0, 16.0, true, (1.0, 1.0, 1.0), a);
        self.circle(x + w - 37.0, 29.0, 15.0, color(1.0, 1.0, 1.0, a * 0.09), true);
        self.txt_c("×", x + w - 52.0, 18.0, 30.0, 18.0, false, (0.82, 0.82, 0.84), a);
        let (mx, my) = self.full.mouse;
        let mut tiles = self.visible_pages();
        tiles.push(16);
        for (pos, &i) in tiles.iter().enumerate() {
            let (tx, ty, tile_w, tile_h) = self.all_tile_xy(x, w, pos);
            let active = i == self.page;
            let pc = PAGE_COLORS[i];
            self.pressable(tx, ty, tile_w, tile_h, 16.0, pc);
            let hov = mx >= tx && mx <= tx + tile_w && my >= ty && my <= ty + tile_h;
            let ty = if hov { ty - 1.0 } else { ty };
            if active {
                self.rrect(tx, ty, tile_w, tile_h, 16.0,
                           color(pc.0, pc.1, pc.2, a * 0.18));
                self.rrect_stroke(tx + 0.5, ty + 0.5, tile_w - 1.0, tile_h - 1.0,
                                  16.0, color(pc.0, pc.1, pc.2, a * 0.65), 1.0);
            } else {
                self.rrect(tx, ty, tile_w, tile_h, 16.0,
                           color(1.0, 1.0, 1.0, a * if hov { 0.13 } else { 0.055 }));
            }
            if self.full.on("pageIcons") {
                self.rrect(tx + tile_w / 2.0 - 15.0, ty + 14.0, 30.0, 30.0, 11.0,
                           color(pc.0, pc.1, pc.2, a * 0.16));
                self.dock_icon(i, tx + tile_w / 2.0, ty + 29.0, page_color(i, a));
            }
            self.txt_c(PAGES[i], tx, ty + 49.0, tile_w, 11.0, true,
                       (0.91, 0.91, 0.93), a);
        }
    }
    pub fn all_pages_click(&mut self, cx: f32, cy: f32) -> bool {
        let x = (WIN_W as f32 - self.w) / 2.0;
        if cx > x + self.w - 60.0 && cy < 44.0 {
            self.full.all_open = false;
            return true;
        }
        if cy > self.h - 64.0 {
            return self.dock_click(cx, cy);
        }
        let mut tiles = self.visible_pages();
        tiles.push(16);
        for (pos, &i) in tiles.iter().enumerate() {
            let (tx, ty, tile_w, tile_h) = self.all_tile_xy(x, self.w, pos);
            if cx >= tx && cx <= tx + tile_w && cy >= ty && cy <= ty + tile_h {
                self.full.all_open = false;
                self.goto(i);
                return true;
            }
        }
        true
    }

    /* Toast di dalam panel terbuka (di atas dock): kartu
       polos 54 seperti lama; toast aksi satu baris 60
       dengan tombol yang sama seperti di pill idle, supaya
       perilaku konsisten panel terbuka/tertutup dan tidak
       dobel. Kliknya ditangani click_action_toast sebelum
       handler halaman/dock. */
    pub fn draw_overlays(&mut self, x: f32, w: f32, h: f32, a: f32) {
        self.draw_ghosts(a);
        if let Some(t) = self.full.toast_msg.clone() {
            if t.action.is_some() {
                let (tx, ty, tw, th) = self.panel_toast_geom(x, w, h, &t);
                self.rrect(tx, ty, tw, th, 20.0,
                           color(0.14, 0.14, 0.16, a * 0.98));
                self.draw_action_toast(tx, ty, tw, th, 1.0, a, &t);
            } else {
                let tw = 380.0f32.min(w - 40.0);
                let tx = x + (w - tw) / 2.0;
                let ty = h - 128.0;
                self.rrect(tx, ty, tw, 54.0, 18.0,
                           color(0.14, 0.14, 0.16, a * 0.98));
                self.cat(tx + 30.0, ty + 27.0, 0.9, a);
                self.txt(&self.ellipsize(&t.title, 14.0, true, tw - 70.0),
                         tx + 56.0, ty + 9.0, tw - 70.0, 14.0, true,
                         (1.0, 1.0, 1.0), a);
                self.txt(&self.ellipsize(&t.body, 12.0, false, tw - 70.0),
                         tx + 56.0, ty + 29.0, tw - 70.0, 12.0,
                         false, (0.75, 0.75, 0.78), a);
            }
        }
        /* HUD TIDAK digambar di panel terbuka (preview
           showHud/showHudText: if (expanded) return) — dulu
           overlay ini menimpa seek/controls Music. HUD antre
           di hud_pending dan tampil di pill idle setelah panel
           nutup (flush di tick). */
    }
    /* Lebar toast aksi logis (belum skala idle): ikon 36 +
       teks terukur + tombol terukur + x, maks 520 (ACC Aru:
       ukuran biasa, bukan panel mini). Teks yang kelebihan
       di-ellipsis saat digambar. */
    pub fn action_toast_width(&self, t: &PillToast) -> f32 {
        let Some(action) = &t.action else { return 380.0 };
        let text_w = self.measure_text(&t.title, 15.0, true)
            .max(self.measure_text(&t.body, 12.0, false));
        let btns: f32 = action.labels(&self.full.value("todoSnooze"))
            .iter()
            .map(|l| (self.measure_text(l, 13.0, true) + 30.0).max(64.0))
            .sum::<f32>()
            + 7.0 * (action.labels(&self.full.value("todoSnooze")).len() as f32 - 1.0).max(0.0);
        (14.0 + 36.0 + 11.0 + text_w + 12.0 + btns + 7.0 + 26.0 + 10.0)
            .clamp(360.0, 520.0)
    }
    pub fn panel_toast_geom(&self, x: f32, w: f32, h: f32,
                            t: &PillToast) -> (f32, f32, f32, f32) {
        let tw = self.action_toast_width(t).min(w - 40.0);
        // Panel kecil (Ask AI pill 720x78): kartu menimpa pill
        // sementara, bukan keluar layar di y negatif.
        (x + (w - tw) / 2.0, (h - 134.0).max(4.0), tw, 60.0)
    }
    /* Rect tombol aksi + x di dalam rect toast (x,y,w,h)
       berskala sc, rata kanan. Satu sumber draw + klik. */
    pub fn action_toast_btns(&self, x: f32, y: f32, w: f32, h: f32,
                             sc: f32, t: &PillToast)
        -> (Vec<(f32, f32, f32, f32)>, (f32, f32, f32, f32)) {
        let labels = t.action.as_ref()
            .map(|a| a.labels(&self.full.value("todoSnooze")))
            .unwrap_or_default();
        let close = (x + w - 36.0 * sc, y + (h - 26.0 * sc) / 2.0,
                     26.0 * sc, 26.0 * sc);
        let mut right = close.0 - 7.0 * sc;
        let mut btns = Vec::new();
        for label in labels.iter().rev() {
            let bw = (self.measure_text(label, 13.0, true) + 30.0)
                .max(64.0) * sc;
            right -= bw;
            btns.push((right, y + (h - 36.0 * sc) / 2.0, bw, 36.0 * sc));
            right -= 7.0 * sc;
        }
        btns.reverse();
        (btns, close)
    }
    /* Isi toast aksi satu baris: ikon lingkaran (kucing,
       Water logo air), judul/isi, tombol utama aksen +
       kedua gelap, x kecil, bar waktu tipis di bawah. */
    pub fn draw_action_toast(&mut self, x: f32, y: f32, w: f32, h: f32,
                             sc: f32, a: f32, t: &PillToast) {
        let Some(action) = &t.action else { return };
        let accent = action.accent();
        let (btns, close) = self.action_toast_btns(x, y, w, h, sc, t);
        let cy = y + h / 2.0;
        self.circle(x + 32.0 * sc, cy, 18.0 * sc,
                    color(accent.0, accent.1, accent.2, a * 0.16), true);
        if matches!(action, ToastAction::Water) {
            // Logo air minum: tetes biru (lingkaran + ujung atas).
            let blue = color(0.30, 0.70, 1.0, a);
            self.circle(x + 32.0 * sc, cy + 5.0 * sc, 8.0 * sc, blue, true);
            self.line(x + 25.5 * sc, cy + 2.0 * sc,
                      x + 32.0 * sc, cy - 12.0 * sc, 5.0 * sc, blue);
            self.line(x + 38.5 * sc, cy + 2.0 * sc,
                      x + 32.0 * sc, cy - 12.0 * sc, 5.0 * sc, blue);
            self.circle(x + 29.0 * sc, cy + 6.0 * sc, 2.2 * sc,
                        color(1.0, 1.0, 1.0, a * 0.75), true);
        } else {
            self.cat(x + 32.0 * sc, cy, 0.62 * sc, a);
        }
        let text_x = x + 61.0 * sc;
        let btn_left = btns.first().map(|b| b.0).unwrap_or(close.0);
        let avail = (btn_left - text_x - 12.0 * sc).max(40.0);
        self.txt(&self.ellipsize(&t.title, 15.0 * sc, true, avail),
                 text_x, cy - 17.0 * sc, avail, 15.0 * sc, true,
                 (1.0, 1.0, 1.0), a);
        self.txt(&self.ellipsize(&t.body, 12.0 * sc, false, avail),
                 text_x, cy + 1.0 * sc, avail, 12.0 * sc, false,
                 (0.75, 0.75, 0.78), a);
        let labels = action.labels(&self.full.value("todoSnooze"));
        let (mx, my) = self.full.mouse;
        for (i, (bx, by, bw, bh)) in btns.iter().enumerate() {
            let hov = mx >= *bx && mx <= bx + bw && my >= *by && my <= by + bh;
            let bg = if i == 0 {
                let f = if hov { 1.12 } else { 1.0 };
                ((accent.0 * f).min(1.0), (accent.1 * f).min(1.0),
                 (accent.2 * f).min(1.0))
            } else if hov { (0.20, 0.20, 0.23) } else { (0.15, 0.15, 0.17) };
            self.pressable(*bx, *by, *bw, *bh, bh / 2.0, accent);
            self.rrect(*bx, *by, *bw, *bh, bh / 2.0,
                       color(bg.0, bg.1, bg.2, a));
            self.txt_c(&labels[i], *bx, by + bh / 2.0 - 8.0 * sc, *bw,
                       13.0 * sc, true, (1.0, 1.0, 1.0), a);
        }
        let hov = mx >= close.0 && mx <= close.0 + close.2
            && my >= close.1 && my <= close.1 + close.3;
        self.pressable(close.0, close.1, close.2, close.3, close.2 / 2.0,
                       accent);
        self.circle(close.0 + close.2 / 2.0, close.1 + close.3 / 2.0,
                    close.2 / 2.0,
                    color(1.0, 1.0, 1.0, a * if hov { 0.18 } else { 0.10 }),
                    true);
        self.txt_c("×", close.0, close.1 + close.3 / 2.0 - 9.0 * sc,
                   close.2, 15.0 * sc, false, (0.80, 0.80, 0.84), a);
        // Bar waktu tipis: sisa durasi toast.
        let remain = t.until.saturating_sub(now_tick()) as f32
            / t.dur.max(1) as f32;
        let bar_w = (w - 36.0 * sc).max(0.0);
        self.rrect(x + 18.0 * sc, y + h - 5.0 * sc, bar_w, 2.5 * sc,
                   1.25 * sc, color(1.0, 1.0, 1.0, a * 0.12));
        if remain > 0.0 {
            self.rrect(x + 18.0 * sc, y + h - 5.0 * sc,
                       (bar_w * remain.clamp(0.0, 1.0)).max(2.5 * sc),
                       2.5 * sc, 1.25 * sc,
                       color(accent.0, accent.1, accent.2, a * 0.85));
        }
    }
    /* Klik toast aksi di rect (x,y,w,h) berskala sc.
       Return true bila titik di dalam toast (klik ditelan,
       panel tidak ikut terbuka); tombol/x menjalankan aksi
       sekali lalu toast dibuang. */
    pub fn click_action_toast(&mut self, cx: f32, cy: f32,
                              x: f32, y: f32, w: f32, h: f32, sc: f32,
                              panel: bool) -> bool {
        if cx < x || cx > x + w || cy < y || cy > y + h {
            return false;
        }
        // Notif Windows sedang menimpa pill: tombol aksi tidak
        // terlihat, klik jangan sampai mengenai tombol hantu.
        if !panel && self.toast.is_some() { return true; }
        let t = if panel { self.full.toast_msg.clone() }
                else { self.full.pill_toast.clone() };
        let Some(t) = t else { return false };
        if t.action.is_none() { return false; }
        let (btns, close) = self.action_toast_btns(x, y, w, h, sc, &t);
        let hit = |r: &(f32, f32, f32, f32)|
            cx >= r.0 && cx <= r.0 + r.2 && cy >= r.1 && cy <= r.1 + r.3;
        let idx = btns.iter().position(|r| hit(r));
        if idx.is_none() && !hit(&close) {
            return true; // badan toast: telan klik, tanpa aksi
        }
        if panel { self.full.toast_msg = None; }
        else { self.full.pill_toast = None; }
        self.hover_latch = true;
        if let Some(i) = idx {
            self.run_toast_action(t.action.clone().unwrap(), i);
        }
        self.full.needs_draw = true;
        true
    }
    fn run_toast_action(&mut self, action: ToastAction, idx: usize) {
        let now = now_tick();
        match action {
            ToastAction::PomoFocusDone => {
                if idx == 0 {
                    // Start break: fase break sudah siap, jalan.
                    self.pomo_focus = false;
                    self.full.prev_pomo_focus = false;
                    self.pomo_left = self.pomo_total();
                    self.pomo_running = true;
                } else {
                    // Snooze: fokus ekstra 5 menit, sesi tidak
                    // nambah lagi saat ekstra ini selesai.
                    self.pomo_focus = true;
                    self.full.prev_pomo_focus = true;
                    self.full.pomo_extra_focus = true;
                    self.pomo_left = 5.0 * 60.0;
                    self.pomo_running = true;
                }
            }
            ToastAction::PomoBreakDone => {
                if idx == 0 {
                    self.pomo_focus = true;
                    self.full.prev_pomo_focus = true;
                    self.pomo_left = self.pomo_total();
                    self.pomo_running = true;
                } else {
                    self.pomo_focus = false;
                    self.full.prev_pomo_focus = false;
                    self.pomo_left = 5.0 * 60.0;
                    self.pomo_running = true;
                }
            }
            ToastAction::Water => {
                if idx == 0 {
                    // Segelas = increment tombol Drink (+250).
                    self.water_ml += 250;
                    save_state(self.water_ml, &self.todos);
                    self.full.water_snooze_at = 0;
                } else {
                    self.full.water_snooze_at = now + 15 * 60_000;
                }
            }
            ToastAction::Prayer(name, time) => {
                self.full.prayer_snooze =
                    Some((now + 5 * 60_000, name, time));
            }
            ToastAction::Timer(total) => {
                let dur = if idx == 0 { total } else { 5.0 * 60.0 };
                self.full.timer_total = dur;
                self.full.timer_left = dur;
                self.full.timer_running = true;
            }
            ToastAction::Todo => {
                if idx == 0 {
                    self.expanded = true;
                    self.hover_latch = false;
                    self.hover_hold_w = 560.0;
                    self.hover_hold_h = OPEN_H;
                    self.goto(4);
                } else {
                    let mins: u64 = self.full.value("todoSnooze")
                        .parse().unwrap_or(5);
                    self.full.todo_snooze_at = now + mins * 60_000;
                    self.full.todo_remind_at = now;
                }
            }
            ToastAction::Update(version) => {
                if idx == 0 {
                    self.full.settings_menu = 17;
                    self.full.settings_scroll = 0.0;
                    self.open_settings();
                } else {
                    // Later: jangan toast versi ini lagi;
                    // About tetap menunjukkannya manual.
                    self.full.val.insert(
                        "updateDismissedVersion".into(), version);
                    self.full.save();
                }
            }
        }
    }
    /* Kursor di atas tombol/x toast aksi (pill atau panel)? */
    pub fn action_toast_hover(&self) -> bool {
        let (mx, my) = self.full.mouse;
        let hit = |r: &(f32, f32, f32, f32)|
            mx >= r.0 && mx <= r.0 + r.2 && my >= r.1 && my <= r.1 + r.3;
        if let Some(t) = &self.full.pill_toast {
            if t.action.is_some() && !self.expanded {
                let x = (WIN_W as f32 - self.w) / 2.0;
                let (btns, close) = self.action_toast_btns(
                    x, 0.0, self.w, self.h, self.idle_scale(), t);
                return btns.iter().any(|r| hit(r)) || hit(&close);
            }
        }
        if let Some(t) = &self.full.toast_msg {
            if t.action.is_some() && self.expanded {
                let x = (WIN_W as f32 - self.w) / 2.0;
                let (tx, ty, tw, th) =
                    self.panel_toast_geom(x, self.w, self.h, t);
                let (btns, close) =
                    self.action_toast_btns(tx, ty, tw, th, 1.0, t);
                return btns.iter().any(|r| hit(r)) || hit(&close);
            }
        }
        false
    }
    /* Buang toast aksi sejenis (aktif/antre/panel) karena
       user sudah bertindak manual di halamannya. */
    pub fn clear_toast_action(&mut self, kind: &ToastAction) {
        let same = |t: &PillToast| t.action.as_ref()
            .map(|a| a.same_kind(kind)).unwrap_or(false);
        if self.full.pill_toast.as_ref().map(|t| same(t)).unwrap_or(false) {
            self.full.pill_toast = None;
        }
        if self.full.toast_msg.as_ref().map(|t| same(t)).unwrap_or(false) {
            self.full.toast_msg = None;
        }
        self.full.pill_toast_queue.retain(|q| !q.action.as_ref()
            .map(|a| a.same_kind(kind)).unwrap_or(false));
    }
    /* Ghost vacuum: kartu lurus menyusut ke tombol clear/trash,
       tanpa muter (sama WebView), stagger dari waktu mulai. */
    pub fn draw_ghosts(&mut self, a: f32) {
        let now = now_tick();
        self.full.ghosts.retain(|g| now < g.7 + 560);
        let ghosts = self.full.ghosts.clone();
        for (label, gx, gy, gw, gh, tx, ty, start) in ghosts {
            if now < start {
                continue;
            }
            let t = ((now - start) as f32 / 560.0).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            let scale = 1.0 - e * 0.94;
            let cx = gx + gw / 2.0 + (tx - (gx + gw / 2.0)) * e;
            let cy = gy + gh / 2.0 + (ty - (gy + gh / 2.0)) * e;
            let (w2, h2) = (gw * scale, gh * scale);
            let alpha = a * (1.0 - e) * 0.9;
            self.rrect(cx - w2 / 2.0, cy - h2 / 2.0, w2, h2, 14.0 * scale,
                       color(1.0, 1.0, 1.0, alpha * 0.16));
            if scale > 0.35 {
                self.txt(&truncate(&label, 40), cx - w2 / 2.0 + 14.0,
                         cy - 8.0, (w2 - 24.0).max(10.0), 13.0, true,
                         (1.0, 1.0, 1.0), alpha);
            }
        }
    }
    /* Toast generik (feedback) + toast aksi reminder SATU
       jalur tampil: panel terbuka -> kartu di dalam panel;
       panel tertutup -> pill idle melebar. Prioritas pill:
       notif Windows > toast ini > charge/device (digate di
       step) > HUD (antre) > lirik/minimal. Bila pill sibuk,
       toast antre (polos maks 20 dtk, aksi maks 60 dtk
       supaya tidak kedaluwarsa sebelum sempat diklik). */
    pub fn toast(&mut self, title: &str, body: &str) {
        self.toast_ms(title, body, 7000);
    }
    pub fn toast_ms(&mut self, title: &str, body: &str, pill_ms: u64) {
        self.toast_inner(title, body, pill_ms, None);
    }
    /* Toast aksi reminder: 20 detik, tombol bisa diklik. */
    pub fn toast_action(&mut self, title: &str, body: &str,
                        action: ToastAction) {
        // Satu toast aksi sejenis saja: yang lama diganti.
        self.clear_toast_action(&action);
        self.toast_inner(title, body, 20_000, Some(action));
    }
    fn toast_inner(&mut self, title: &str, body: &str, pill_ms: u64,
                   action: Option<ToastAction>) {
        // Kartu panel sudah terisi: antre, jangan menimpa
        // (terutama toast aksi yang belum diklik).
        if self.expanded && self.full.settings_hwnd == 0
            && self.full.toast_msg.is_none() {
            let dur = if action.is_some() { 20_000 } else { 8000 };
            self.full.toast_msg = Some(PillToast {
                title: title.into(), body: body.into(),
                until: now_tick() + dur, dur, action,
            });
        } else {
            self.toast_pill_inner(title, body, pill_ms, action);
        }
        self.full.needs_draw = true;
    }
    /* Paksa jalur pill (hasil Shelf drag-out: panel masih
       terbaca expanded sesaat sesudah drop di luar). */
    pub fn toast_pill(&mut self, title: &str, body: &str, pill_ms: u64) {
        self.toast_pill_inner(title, body, pill_ms, None);
    }
    fn toast_pill_inner(&mut self, title: &str, body: &str,
                        pill_ms: u64, action: Option<ToastAction>) {
        let busy = self.full.settings_hwnd != 0 || self.toast.is_some()
            || self.charge_toast.is_some()
            || self.device_toast.is_some() || self.full.hud.is_some()
            || self.full.pill_toast.is_some()
            || !self.full.pill_toast_queue.is_empty();
        if busy {
            if self.full.pill_toast_queue.len() < 4 {
                self.full.pill_toast_queue.push(QueuedToast {
                    title: title.into(), body: body.into(),
                    queued: now_tick(), dur: pill_ms, action,
                });
            }
        } else {
            self.full.pill_toast = Some(PillToast {
                title: title.into(), body: body.into(),
                until: now_tick() + pill_ms, dur: pill_ms, action,
            });
        }
        self.full.needs_draw = true;
    }
    /* HUD persis preview: hanya pill idle, 1800 ms. Panel
       terbuka / toast notif-charge-device aktif -> antre
       yang terbaru saja, tampil di pill setelah nutup
       (maks umur antre 6 dtk di tick, supaya tidak basi). */
    pub fn queue_hud(&mut self, label: String, frac: f32) {
        let now = now_tick();
        // Headset colok/cabut: volume endpoint ikut berubah,
        // HUD volume jangan mendahului/menimpa toast device.
        if label.starts_with("Volume")
            && now < self.full.vol_hud_suppress_until { return; }
        if self.expanded || self.toast.is_some()
            || self.charge_toast.is_some() || self.device_toast.is_some()
            || self.full.pill_toast.is_some() {
            self.full.hud_pending = Some((label, frac, now));
        } else {
            self.full.hud = Some((label, frac, now + 1800));
            self.full.hud_pending = None;
        }
        self.full.needs_draw = true;
    }
}

/* ================= Ask AI multi-attachment ================= */

impl State {
    pub fn attachment_error(&self,
        att: &crate::attachments::AiAttachment) -> Option<String> {
        crate::attachments::effective_error(att, self.full.ai_provider)
    }

    /* Rect chip tray satu sumber draw+klik: chip 148x38,
       gap 8, viewport selebar konten chat, scroll horizontal.
       Return (id, chip rect, close rect). */
    pub fn ai_tray_rects(&self, x: f32, w: f32)
        -> Vec<(u64, (f32, f32, f32, f32), (f32, f32, f32, f32))> {
        let pad = 34.0;
        let view_w = w - pad * 2.0;
        let content_w = if self.full.ai_attach.is_empty() {
            0.0
        } else {
            self.full.ai_attach.len() as f32 * 156.0 - 8.0
        };
        let scroll = self.full.ai_attach_scroll
            .clamp(0.0, (content_w - view_w).max(0.0));
        let ty = self.h - 132.0;
        self.full.ai_attach.iter().enumerate().map(|(i, att)| {
            let cx = x + pad + i as f32 * 156.0 - scroll;
            (att.id, (cx, ty, 148.0, 38.0),
             (cx + 122.0, ty + 5.0, 28.0, 28.0))
        }).collect()
    }

    fn ai_tray_scroll_to_end(&mut self) {
        let content_w = if self.full.ai_attach.is_empty() {
            0.0
        } else {
            self.full.ai_attach.len() as f32 * 156.0 - 8.0
        };
        self.full.ai_attach_scroll =
            (content_w - (FULL_W - 68.0)).max(0.0);
    }

    fn make_attachment(&mut self, name: String, path: Option<String>,
                       bytes: Option<std::sync::Arc<Vec<u8>>>,
                       size: u64, head: &[u8],
                       full_text: Option<&[u8]>, is_dir: bool,
                       image_bytes: Option<&[u8]>)
        -> crate::attachments::AiAttachment {
        use crate::attachments::*;
        let (kind, mut error) = classify(&name, size, head, full_text, is_dir);
        let mut thumb = None;
        if error.is_none() {
            if let AttachKind::Image(_) = kind {
                if let Some(data) = image_bytes {
                    thumb = decode_thumb(data).map(std::sync::Arc::new);
                    if thumb.is_none() {
                        error = Some("Could not decode this image".into());
                    }
                }
            }
        }
        // Total tray cap: chip tetap tampil sebagai error,
        // bukan dibuang diam-diam.
        let total: u64 = self.full.ai_attach.iter().map(|a| a.size).sum();
        if error.is_none() && total.saturating_add(size) > MAX_TOTAL_BYTES {
            error = Some("Tray total over 20 MB".into());
        }
        let id = self.full.ai_attach_next_id;
        self.full.ai_attach_next_id += 1;
        AiAttachment {
            id, name, path, bytes, kind, size, error, thumb,
        }
    }

    /* Tambah file path ke tray. Return (added, duplicates,
       errors, over_cap). */
    pub fn add_attachment_paths(&mut self, paths: Vec<String>)
        -> (usize, usize, usize, usize) {
        use crate::attachments::*;
        let (mut added, mut dup, mut errors, mut over) = (0, 0, 0, 0);
        for path in paths {
            if self.full.ai_attach.len() >= MAX_ATTACHMENTS {
                over += 1;
                continue;
            }
            let key = format!("path:{}", normalize_path(&path));
            if self.full.ai_attach.iter().any(|a| a.dedupe_key() == key) {
                dup += 1;
                continue;
            }
            let name = std::path::Path::new(&path).file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            let meta = std::fs::metadata(&path);
            let (size, is_dir) = match &meta {
                Ok(m) => (m.len(), m.is_dir()),
                Err(_) => (0, false),
            };
            if meta.is_err() {
                let att = self.make_attachment(
                    name, Some(path), None, 0, &[], None, false, None);
                let mut att = att;
                att.error = Some("File not found".into());
                errors += 1;
                self.full.ai_attach.push(att);
                added += 1;
                continue;
            }
            // Baca seperlunya untuk validasi/thumbnail saja:
            // teks <=1MB penuh, gambar <=10MB penuh, PDF head.
            let lower = path.to_lowercase();
            let is_text = [".txt", ".md", ".markdown", ".csv", ".json", ".log"]
                .iter().any(|e| lower.ends_with(e));
            let data: Option<Vec<u8>> = if is_dir {
                None
            } else if is_text && size <= MAX_TEXT_BYTES {
                std::fs::read(&path).ok()
            } else if !is_text && size <= MAX_IMAGE_PDF_BYTES
                && !lower.ends_with(".pdf") {
                std::fs::read(&path).ok()
            } else {
                // Head 32 byte untuk sniff PDF/tipe besar.
                use std::io::Read;
                std::fs::File::open(&path).and_then(|mut f| {
                    let mut buf = vec![0u8; 32];
                    let n = f.read(&mut buf)?;
                    buf.truncate(n);
                    Ok(buf)
                }).ok()
            };
            let head: &[u8] = data.as_deref().unwrap_or(&[]);
            let att = self.make_attachment(
                name, Some(path), None, size, head,
                if is_text { data.as_deref() } else { None },
                is_dir,
                if is_text { None } else { data.as_deref() });
            if self.attachment_error(&att).is_some() {
                errors += 1;
            }
            self.full.ai_attach.push(att);
            added += 1;
        }
        if added > 0 {
            self.ai_tray_scroll_to_end();
            self.full.ai_chat = true;
            self.full.needs_draw = true;
        }
        (added, dup, errors, over)
    }

    pub fn add_attachment_bytes(&mut self, name: String, path: String,
                                data: Vec<u8>) -> bool {
        use crate::attachments::*;
        if self.full.ai_attach.len() >= MAX_ATTACHMENTS {
            self.toast("Attachment tray full",
                       "Remove one first (max 10).");
            return false;
        }
        let arc = std::sync::Arc::new(data);
        let probe = AiAttachment {
            id: 0, name: name.clone(), path: None,
            bytes: Some(arc.clone()), kind: AttachKind::Unsupported,
            size: arc.len() as u64, error: None, thumb: None,
        };
        if self.full.ai_attach.iter()
            .any(|a| a.dedupe_key() == probe.dedupe_key()) {
            self.toast("Already attached", &name);
            return false;
        }
        let att = self.make_attachment(
            name, Some(path), Some(arc.clone()), arc.len() as u64,
            &arc, None, false, Some(&arc));
        self.full.ai_attach.push(att);
        self.ai_tray_scroll_to_end();
        self.full.ai_chat = true;
        self.full.needs_draw = true;
        true
    }

    pub fn remove_attachment(&mut self, id: u64) {
        self.full.ai_attach.retain(|a| a.id != id);
        self.attach_bmps.remove(&id);
        let content_w = if self.full.ai_attach.is_empty() {
            0.0
        } else {
            self.full.ai_attach.len() as f32 * 156.0 - 8.0
        };
        self.full.ai_attach_scroll = self.full.ai_attach_scroll
            .clamp(0.0, (content_w - (FULL_W - 68.0)).max(0.0));
        self.full.needs_draw = true;
    }

    /* Thumbnail lampiran: bitmap D2D cache per id, cover-crop
       ke kotak tujuan dari thumbnail aspect-asli. */
    pub fn draw_attachment_thumb(&mut self,
        att: &crate::attachments::AiAttachment,
        x: f32, y: f32, w: f32, h: f32, a: f32) -> bool {
        let Some(thumb) = att.thumb.clone() else { return false };
        if !self.attach_bmps.contains_key(&att.id) {
            unsafe {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let Ok(bmp) = self.rt.cast::<ID2D1RenderTarget>()
                    .and_then(|rt| rt.CreateBitmap(
                        D2D_SIZE_U { width: thumb.width, height: thumb.height },
                        Some(thumb.px.as_ptr() as *const std::ffi::c_void),
                        thumb.width * 4, &props)) else {
                    return false;
                };
                self.attach_bmps.insert(att.id, bmp);
            }
        }
        let Some(bmp) = self.attach_bmps.get(&att.id).cloned() else {
            return false;
        };
        // Cover: potong tengah sumber mengikuti aspect tujuan.
        let (tw, th) = (thumb.width as f32, thumb.height as f32);
        let scale = (w / tw).max(h / th);
        let (sw, sh) = (w / scale, h / scale);
        let src = rect((tw - sw) / 2.0, (th - sh) / 2.0, sw, sh);
        unsafe {
            self.rt.DrawBitmap(&bmp, Some(&rect(x, y, w, h)), a,
                               D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                               Some(&src));
        }
        true
    }

    /* Shelf tambah path (drop OLE / WM_DROPFILES): dedupe
       ternormalisasi, cap 30, toast hasil jujur. */
    pub fn shelf_add_paths(&mut self, paths: Vec<String>) {
        use crate::attachments::normalize_path;
        let existing: std::collections::HashSet<String> = self.full.shelf
            .iter().map(|p| normalize_path(p)).collect();
        let mut seen = existing;
        let mut fresh: Vec<String> = Vec::new();
        let mut dup = 0usize;
        for path in paths {
            let key = normalize_path(&path);
            if seen.contains(&key) {
                dup += 1;
            } else {
                seen.insert(key);
                fresh.push(path);
            }
        }
        let room = 30usize.saturating_sub(self.full.shelf.len());
        let take = fresh.len().min(room);
        let overflow = fresh.len() - take;
        if take > 0 {
            let mut next: Vec<String> = fresh[..take].to_vec();
            next.extend(self.full.shelf.iter().cloned());
            self.full.shelf = next;
            self.full.shelf_success_at = now_tick();
            self.full.shelf_new_at = now_tick();
            self.full.shelf_new_count = take;
            self.full.shelf_scroll = 0.0;
            self.full.save();
            let title = if take == 1 {
                "Added to Shelf".to_string()
            } else {
                format!("Added {take} files to Shelf")
            };
            let mut body = "Originals unchanged".to_string();
            if dup > 0 {
                body += &format!(" · {dup} already there");
            }
            if overflow > 0 {
                body += &format!(" · Shelf full, {overflow} skipped");
            }
            self.toast(&title, &body);
        } else if dup > 0 && overflow == 0 {
            self.toast("Already on Shelf",
                       "Originals unchanged · nothing duplicated");
        } else if overflow > 0 {
            self.toast("Shelf is full",
                       "Remove a file first (max 30). Originals unchanged.");
        } else {
            self.toast("Could not add to Shelf",
                       "No files were received. Originals unchanged.");
        }
        self.page = 3;
        self.full.all_open = false;
        self.expanded = true;
        self.full.needs_draw = true;
    }

    /* Routing drop bersama OLE + WM_DROPFILES fallback. */
    pub fn drop_paths_route(&mut self, paths: Vec<String>, route: u8) {
        match route {
            2 => {
                if self.full.ai_busy {
                    self.toast("Ask AI is sending",
                               "Wait for the reply, then drop again.");
                    return;
                }
                let (added, dup, errors, over) =
                    self.add_attachment_paths(paths);
                self.page = 5;
                self.full.ai_chat = true;
                self.expanded = true;
                if added > 0 && errors == 0 {
                    self.toast(
                        &format!("Attached {added} file{}", if added == 1 { "" } else { "s" }),
                        "Review the tray, then press Send.");
                } else if added > 0 {
                    self.toast(
                        &format!("Attached {added} file{}", if added == 1 { "" } else { "s" }),
                        &format!("{errors} marked with an error in the tray."));
                } else if dup > 0 {
                    self.toast("Already attached", "Nothing was duplicated.");
                } else if over > 0 {
                    self.toast("Attachment tray full",
                               "Remove one first (max 10).");
                }
            }
            3 => {
                if let Some(path) = paths.first() {
                    self.ocr_file(&path.clone());
                }
            }
            _ => self.shelf_add_paths(paths),
        }
        self.full.needs_draw = true;
    }

    /* Ctrl+V di Ask AI: file clipboard -> lampiran path;
       gambar/screenshot -> PNG tersimpan di app data +
       lampiran; teks ditangani pemanggil. True = tertangani. */
    pub fn paste_ai_clipboard(&mut self) -> bool {
        if self.full.ai_busy {
            self.toast("Ask AI is sending",
                       "Wait for the reply, then paste again.");
            return true;
        }
        if let Some(files) = clipboard_files() {
            if !files.is_empty() {
                self.drop_paths_route(files, 2);
                return true;
            }
        }
        if let Some((name, path, data)) = clipboard_image_png_file() {
            if self.add_attachment_bytes(name.clone(), path, data) {
                self.toast("Screenshot attached", &name);
            }
            return true;
        }
        false
    }
}

/* Decode thumbnail gambar via WIC: aspect asli, sisi maks
   96, PBGRA premultiplied. Cap dimensi sebelum alokasi
   supaya gambar raksasa tidak meledakkan memori. */
pub fn decode_thumb(bytes: &[u8]) -> Option<crate::attachments::Thumb> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA,
        IWICBitmapSource, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None,
                             CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateMemStream(Some(bytes))?;
        let decoder = factory.CreateDecoderFromStream(
            &stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > 8192 || h > 8192
            || (w as u64) * (h as u64) > 40_000_000 {
            return None;
        }
        let scale = (96.0 / w as f32).min(96.0 / h as f32).min(1.0);
        let tw = ((w as f32 * scale).round() as u32).max(1);
        let th = ((h as f32 * scale).round() as u32).max(1);
        let source: IWICBitmapSource = if (tw, th) != (w, h) {
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler.Initialize(&frame, tw, th,
                              WICBitmapInterpolationModeFant).ok()?;
            scaler.cast().ok()?
        } else {
            frame.cast().ok()?
        };
        let converter = factory.CreateFormatConverter().ok()?;
        converter.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA,
                             WICBitmapDitherTypeNone, None, 0.0,
                             WICBitmapPaletteTypeCustom).ok()?;
        let stride = tw * 4;
        let mut px = vec![0u8; (stride * th) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut px).ok()?;
        Some(crate::attachments::Thumb { width: tw, height: th, px })
    }
}

/* File di clipboard (CF_HDROP, copy dari Explorer). */
pub fn clipboard_files() -> Option<Vec<String>> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut out = None;
        if let Ok(h) = GetClipboardData(15) {
            let size = GlobalSize(HGLOBAL(h.0));
            let ptr = GlobalLock(HGLOBAL(h.0));
            if !ptr.is_null() && size >= 20 {
                let bytes = std::slice::from_raw_parts(ptr as *const u8, size);
                let offset = u32::from_le_bytes(
                    bytes[0..4].try_into().unwrap_or([0; 4])) as usize;
                let wide = u32::from_le_bytes(
                    bytes[16..20].try_into().unwrap_or([0; 4])) != 0;
                let mut paths = Vec::new();
                if offset < size && wide {
                    let units: Vec<u16> = bytes[offset..].chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                    let mut start = 0usize;
                    for i in 0..units.len() {
                        if units[i] == 0 {
                            if i == start { break; }
                            paths.push(String::from_utf16_lossy(&units[start..i]));
                            start = i + 1;
                        }
                    }
                }
                if !paths.is_empty() {
                    out = Some(paths);
                }
                let _ = GlobalUnlock(HGLOBAL(h.0));
            }
        }
        let _ = CloseClipboard();
        out
    }
}

fn attachments_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&base).join("NotchNative").join("attachments")
}

fn screenshot_path() -> (String, std::path::PathBuf) {
    let (y, m, d, hh, mm) = today_ymd();
    let sec = unsafe { GetLocalTime().wSecond };
    let dir = attachments_dir();
    let _ = std::fs::create_dir_all(&dir);
    for n in 0..100 {
        let name = if n == 0 {
            format!("Screenshot {y}{m:02}{d:02}-{hh:02}{mm:02}{sec:02}.png")
        } else {
            format!("Screenshot {y}{m:02}{d:02}-{hh:02}{mm:02}{sec:02}-{n}.png")
        };
        let path = dir.join(&name);
        if !path.exists() {
            return (name, path);
        }
    }
    let name = format!("Screenshot {y}{m:02}{d:02}-{hh:02}{mm:02}{sec:02}-x.png");
    (name.clone(), dir.join(name))
}

/* Transcode gambar (BMP dari DIB clipboard) ke file PNG via
   WIC encoder, sisi terpanjang maks 2048. */
fn transcode_to_png_file(bytes: &[u8], out_path: &std::path::Path) -> bool {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng,
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone,
        WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(factory) = CoCreateInstance::<_, IWICImagingFactory>(
            &CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) else {
            return false;
        };
        let Some(stream) = SHCreateMemStream(Some(bytes)) else {
            return false;
        };
        let Ok(decoder) = factory.CreateDecoderFromStream(
            &stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand) else {
            return false;
        };
        let Ok(frame) = decoder.GetFrame(0) else { return false };
        let (mut w, mut h) = (0u32, 0u32);
        if frame.GetSize(&mut w, &mut h).is_err() || w == 0 || h == 0
            || w > 8192 || h > 8192 || (w as u64) * (h as u64) > 40_000_000 {
            return false;
        }
        let longest = w.max(h);
        let (tw, th) = if longest > 2048 {
            ((w * 2048 / longest).max(1), (h * 2048 / longest).max(1))
        } else {
            (w, h)
        };
        let source: IWICBitmapSource = if (tw, th) != (w, h) {
            let Ok(scaler) = factory.CreateBitmapScaler() else {
                return false;
            };
            if scaler.Initialize(&frame, tw, th,
                                 WICBitmapInterpolationModeFant).is_err() {
                return false;
            }
            match scaler.cast() { Ok(s) => s, Err(_) => return false }
        } else {
            match frame.cast() { Ok(s) => s, Err(_) => return false }
        };
        let Ok(converter) = factory.CreateFormatConverter() else {
            return false;
        };
        if converter.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA,
                                WICBitmapDitherTypeNone, None, 0.0,
                                WICBitmapPaletteTypeCustom).is_err() {
            return false;
        }
        let Ok(encoder) = factory.CreateEncoder(
            &GUID_ContainerFormatPng, std::ptr::null()) else {
            return false;
        };
        let Ok(out_stream) = factory.CreateStream() else { return false };
        let wide: Vec<u16> = out_path.to_string_lossy().encode_utf16()
            .chain(std::iter::once(0)).collect();
        // GENERIC_WRITE = 0x40000000
        if out_stream.InitializeFromFilename(
            PCWSTR(wide.as_ptr()), 0x4000_0000).is_err() {
            return false;
        }
        if encoder.Initialize(&out_stream, WICBitmapEncoderNoCache).is_err() {
            return false;
        }
        let mut frame_out = None;
        let mut options = None;
        if encoder.CreateNewFrame(&mut frame_out, &mut options).is_err() {
            return false;
        }
        let Some(frame_out) = frame_out else { return false };
        if frame_out.Initialize(options.as_ref()).is_err()
            || frame_out.SetSize(tw, th).is_err() {
            return false;
        }
        let mut fmt = GUID_WICPixelFormat32bppPBGRA;
        if frame_out.SetPixelFormat(&mut fmt).is_err()
            || frame_out.WriteSource(&converter, std::ptr::null()).is_err()
            || frame_out.Commit().is_err()
            || encoder.Commit().is_err() {
            return false;
        }
        true
    }
}

/* Gambar clipboard -> file PNG di app data attachments +
   bytes-nya. Urutan: format terdaftar "PNG" (alpha utuh),
   lalu CF_DIBV5/CF_DIB dibungkus BMP (offset piksel benar
   termasuk color table + mask) lalu transcode WIC. */
pub fn clipboard_image_png_file() -> Option<(String, String, Vec<u8>)> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut png: Option<Vec<u8>> = None;
        let mut bmp: Option<Vec<u8>> = None;
        let png_format = RegisterClipboardFormatW(w!("PNG"));
        if png_format != 0 {
            if let Ok(h) = GetClipboardData(png_format) {
                let size = GlobalSize(HGLOBAL(h.0));
                let ptr = GlobalLock(HGLOBAL(h.0));
                if !ptr.is_null() && size > 8 && size < 20_000_000 {
                    let bytes = std::slice::from_raw_parts(ptr as *const u8, size);
                    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                        png = Some(bytes.to_vec());
                    }
                    let _ = GlobalUnlock(HGLOBAL(h.0));
                }
            }
        }
        if png.is_none() {
            for format in [17u32, 8] {
                if let Ok(h) = GetClipboardData(format) {
                    let size = GlobalSize(HGLOBAL(h.0));
                    let ptr = GlobalLock(HGLOBAL(h.0));
                    if !ptr.is_null() && size > 40 && size < 20_000_000 {
                        let dib = std::slice::from_raw_parts(
                            ptr as *const u8, size);
                        let header = u32::from_le_bytes(
                            dib[0..4].try_into().unwrap_or([40, 0, 0, 0]))
                            as usize;
                        let bpp = if size >= 16 {
                            u16::from_le_bytes(
                                dib[14..16].try_into().unwrap_or([32, 0]))
                        } else { 32 };
                        let compression = if size >= 20 {
                            u32::from_le_bytes(
                                dib[16..20].try_into().unwrap_or([0; 4]))
                        } else { 0 };
                        let clr_used = if header >= 40 && size >= 36 {
                            u32::from_le_bytes(
                                dib[32..36].try_into().unwrap_or([0; 4]))
                        } else { 0 };
                        let table_entries = if bpp <= 8 {
                            if clr_used > 0 { clr_used } else { 1u32 << bpp }
                        } else { 0 };
                        let masks = if compression == 3 && header == 40 {
                            12
                        } else { 0 };
                        let pixel_offset = 14 + header
                            + table_entries as usize * 4 + masks;
                        let mut out = Vec::with_capacity(size + 14);
                        out.extend_from_slice(b"BM");
                        out.extend_from_slice(&((size + 14) as u32).to_le_bytes());
                        out.extend_from_slice(&[0, 0, 0, 0]);
                        out.extend_from_slice(&(pixel_offset as u32).to_le_bytes());
                        out.extend_from_slice(dib);
                        bmp = Some(out);
                        let _ = GlobalUnlock(HGLOBAL(h.0));
                        break;
                    }
                }
            }
        }
        let _ = CloseClipboard();
        let (name, path) = screenshot_path();
        if let Some(data) = png {
            if std::fs::write(&path, &data).is_ok() {
                return Some((name, path.to_string_lossy().into_owned(), data));
            }
            return None;
        }
        let bmp = bmp?;
        if transcode_to_png_file(&bmp, &path) {
            if let Ok(data) = std::fs::read(&path) {
                if !data.is_empty() {
                    return Some((name, path.to_string_lossy().into_owned(), data));
                }
            }
        }
        let _ = std::fs::remove_file(&path);
        None
    }
}

/* ================= halaman ================= */

impl State {
    pub fn draw_full_page(&mut self, page: usize, x: f32, w: f32, a: f32, slide: f32) {
        match page {
            1 => self.draw_pomo(x, w, a, slide),
            2 => self.draw_water(x, w, a, slide),
            3 => self.draw_shelf(x, w, a, slide),
            4 => self.draw_todo(x, w, a, slide),
            5 => self.draw_ai(x, w, a, slide),
            6 => self.draw_widgets(x, w, a, slide),
            7 => self.draw_prayer(x, w, a, slide),
            8 => self.draw_clip(x, w, a, slide),
            9 => self.draw_ocr(x, w, a, slide),
            10 => self.draw_timer(x, w, a, slide),
            11 => self.draw_calendar(x, w, a, slide),
            12 => self.draw_notes(x, w, a, slide),
            13 => self.draw_translate(x, w, a, slide),
            14 => self.draw_today(x, w, a, slide),
            _ => {}
        }
    }
    fn content_bottom(&self) -> f32 {
        self.h - 72.0
    }

    /* Pomodoro sama mockup preview: dua kolom. Normal 494:
       kiri x40 w186 (konten 168, divider x226), mode 13 abu,
       jam 34, "25 min" bold + state ungu, progress ungu;
       kanan x248 w206: This round + Start pill gradasi ungu
       + Reset lingkaran 30, bar sesi 1-4+Long, label, total.
       Expand 680: kiri x30 w252, jam 64, kanan x308 w342.
       Klik label mode = skip Focus/Break (tombol skip mockup
       tersembunyi). Geometri tombol dipakai draw + klik. */
    fn pomo_geom(&self, x: f32, w: f32) -> (f32, f32, f32, f32, f32) {
        // (left_x, left_w, right_x, right_w, top_y)
        if self.page_full {
            (x + 30.0, 252.0, x + 308.0, w - 308.0 - 30.0, 92.0)
        } else {
            (x + 40.0, 186.0, x + 248.0, w - 248.0 - 40.0, 48.0)
        }
    }
    fn draw_pomo(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let (lx, lw, rx, rw, top) = self.pomo_geom(x + slide, w);
        let content_w = lw - 18.0;
        let session = (self.pomo_sessions % 4) + 1;
        let mode = if self.pomo_focus { "Focus" } else { "Break" };
        self.pressable(lx, top, lw - 18.0, 22.0, 11.0, (0.70, 0.42, 1.0));
        self.txt(&format!("{} · {} of 4", mode, session), lx, top,
                 content_w, 13.0, false, GREY, a);
        // Animasi klik Pause/Start (preview ACC Aru): morph ikon
        // pause<->play, teks fade/slide, timer meredup saat
        // paused, status Running ungu -> Paused oranye.
        let total = self.pomo_total();
        let paused_mid = !self.pomo_running && self.pomo_left < total - 0.5;
        let anim_age = now_tick().saturating_sub(self.full.pomo_anim_at);
        let anim_dur = self.anim_dur_ms();
        let anim_t = if self.full.pomo_anim_at > 0 && anim_age < anim_dur {
            let u = anim_age as f32 / anim_dur as f32;
            Some(1.0 - (1.0 - u).powi(3))
        } else { None };
        let from_running = self.full.pomo_anim_from_running;
        let timer_alpha = match anim_t {
            Some(t) => {
                let from = if from_running { 1.0 } else { 0.55 };
                let to = if paused_mid { 0.55 } else { 1.0 };
                from + (to - from) * t
            }
            None => if paused_mid { 0.55 } else { 1.0 },
        };
        let time_size = if self.page_full { 64.0 } else { 34.0 };
        let time_y = top + 24.0;
        self.txt(&format!("{:02}:{:02}", (self.pomo_left / 60.0) as u32,
                          (self.pomo_left % 60.0) as u32),
                 lx, time_y, content_w, time_size, true, (1.0, 1.0, 1.0),
                 a * timer_alpha);
        let sub_y = time_y + if self.page_full { 87.0 } else { 54.0 };
        let dur = if self.pomo_focus && self.full.pomo_extra_focus {
            5
        } else if self.pomo_focus {
            self.full.value("pomoFocus").parse::<u32>().unwrap_or(25)
        } else {
            self.full.value("pomoBreak").parse::<u32>().unwrap_or(5)
        };
        let dur_s = format!("{} min", dur);
        self.txt(&dur_s, lx, sub_y, 90.0, 14.0, true, (1.0, 1.0, 1.0), a);
        let state_x = lx + self.measure_text(&dur_s, 14.0, true) + 12.0;
        let (state, state_c) = if self.pomo_running {
            ("Running", (0.70, 0.42, 1.0))
        } else if paused_mid {
            ("Paused", (1.0, 0.62, 0.04))
        } else {
            ("Ready", (0.70, 0.42, 1.0))
        };
        if let Some(t) = anim_t {
            let (old, old_c) = if from_running {
                ("Running", (0.70, 0.42, 1.0))
            } else {
                ("Paused", (1.0, 0.62, 0.04))
            };
            self.txt(old, state_x, sub_y - 4.0 * t, 90.0, 14.0, true,
                     old_c, a * (1.0 - t));
            self.txt(state, state_x, sub_y + 4.0 * (1.0 - t), 90.0, 14.0,
                     true, state_c, a * t);
        } else {
            self.txt(state, state_x, sub_y, 90.0, 14.0, true, state_c, a);
        }
        let f = (1.0 - self.pomo_left / total.max(1.0)).clamp(0.0, 1.0);
        let prog_y = sub_y + 31.0;
        self.rrect(lx, prog_y, content_w, 5.0, 2.5, color(0.29, 0.29, 0.31, a));
        if f > 0.0 {
            self.rrect(lx, prog_y, (content_w * f).max(5.0), 5.0, 2.5,
                       color(0.70, 0.42, 1.0, a * timer_alpha));
        }
        // Divider kolom
        self.line(lx + lw - 0.5, top, lx + lw - 0.5,
                  if self.page_full { top + 155.0 } else { top + 146.0 },
                  1.0, color(1.0, 1.0, 1.0, a * 0.14));
        // Kanan: This round + Pause/Start + Reset
        let ry = if self.page_full { top + 23.0 } else { top };
        self.txt("This round", rx, ry + 8.0, 90.0, 13.0, false, GREY, a);
        let start_w = 84.0;
        let start_x = rx + rw - 30.0 - 10.0 - start_w;
        self.pressable(start_x, ry, start_w, 34.0, 17.0, (0.65, 0.47, 1.0));
        let (mx, my) = self.full.mouse;
        let hover = mx >= start_x && mx <= start_x + start_w
            && my >= ry && my <= ry + 34.0
            && !self.full.on("reducedMotion");
        let (bx, by, bw, bh) = if hover {
            (start_x - start_w * 0.01, ry - 1.34, start_w * 1.02, 34.0 * 1.02)
        } else {
            (start_x, ry, start_w, 34.0)
        };
        self.rrect(bx, by, bw, bh, bh / 2.0, color(0.48, 0.36, 0.96, a));
        // Ikon + label satu grup terpusat; morph mengikuti anim_t.
        let morph = match anim_t {
            Some(t) => if from_running { t } else { 1.0 - t },
            None => if self.pomo_running { 0.0 } else { 1.0 },
        };
        let label_w = self.measure_text("Pause", 14.0, true)
            .max(self.measure_text("Start", 14.0, true));
        let group_w = 12.0 + 8.0 + label_w;
        let gx = bx + (bw - group_w) / 2.0;
        let cy = by + bh / 2.0;
        if morph < 0.98 {
            let bar_a = a * (1.0 - morph);
            let bar_h = 13.0 * (1.0 - morph * 0.45);
            let spread = 3.2 * (1.0 - morph * 0.55);
            self.rrect(gx + 6.0 - spread - 1.6, cy - bar_h / 2.0,
                       3.2, bar_h, 1.6, color(1.0, 1.0, 1.0, bar_a));
            self.rrect(gx + 6.0 + spread - 1.6, cy - bar_h / 2.0,
                       3.2, bar_h, 1.6, color(1.0, 1.0, 1.0, bar_a));
        }
        if morph > 0.02 {
            self.tri(gx + 6.0, cy, 6.5 * (0.7 + 0.3 * morph), 1.0,
                     color(1.0, 1.0, 1.0, a * morph));
        }
        let label_x = gx + 20.0;
        if let Some(t) = anim_t {
            let old = if from_running { "Pause" } else { "Start" };
            let new = if self.pomo_running { "Pause" } else { "Start" };
            self.txt(old, label_x, cy - 9.0 - 4.0 * t, label_w, 14.0, true,
                     (1.0, 1.0, 1.0), a * (1.0 - t));
            self.txt(new, label_x, cy - 9.0 + 4.0 * (1.0 - t), label_w,
                     14.0, true, (1.0, 1.0, 1.0), a * t);
        } else {
            self.txt(if self.pomo_running { "Pause" } else { "Start" },
                     label_x, cy - 9.0, label_w, 14.0, true,
                     (1.0, 1.0, 1.0), a);
        }
        self.circle(rx + rw - 15.0, ry + 17.0, 15.0,
                    color(1.0, 1.0, 1.0, a * 0.12), true);
        self.txt_c("↻", rx + rw - 30.0, ry + 8.0, 30.0, 15.0, false,
                   (1.0, 1.0, 1.0), a);
        // Bar sesi 1..4 + Long dengan dot pemisah
        let sess_y = ry + 52.0;
        let done = (self.pomo_sessions % 4) as usize;
        let seg_gap = 5.0;
        let seg_w = (rw - seg_gap * 8.0 - 5.0 * 4.0) / 5.0;
        let mut sx = rx;
        for i in 0..5 {
            let on = i < done || (i == done && self.pomo_running);
            self.rrect(sx, sess_y, seg_w, 7.0, 3.5,
                       if on { color(0.56, 0.56, 0.58, a) }
                       else { color(0.23, 0.23, 0.24, a) });
            sx += seg_w;
            if i < 4 {
                self.circle(sx + seg_gap + 2.5, sess_y + 3.5, 2.5,
                            color(0.23, 0.23, 0.24, a), true);
                sx += seg_gap * 2.0 + 5.0;
            }
        }
        // Label 1 2 3 4 Long di bawah segmen masing-masing
        let mut sx = rx;
        for i in 0..5 {
            let lab = ["1", "2", "3", "4", "Long"][i];
            if i == 4 {
                self.txt_r(lab, sx, sess_y + 15.0, seg_w, 12.0, false, GREY, a);
            } else {
                self.txt(lab, sx, sess_y + 15.0, seg_w, 12.0, false, GREY, a);
            }
            sx += seg_w + seg_gap * 2.0 + 5.0;
        }
        let focus_min = self.full.value("pomoFocus").parse::<u32>().unwrap_or(25);
        let break_min = self.full.value("pomoBreak").parse::<u32>().unwrap_or(5);
        let total_min = focus_min * 4 + break_min * 3;
        self.txt(&format!("{} h {:02} min · 4 sessions",
                          total_min / 60, total_min % 60),
                 rx, sess_y + 40.0, rw, 12.5, false, GREY, a);
    }

    /* Water sama mockup: kiri angka + switch reminder + sub +
       progress + Drink/Settings, kanan ring %. Klik ring
       +500 ml, klik angka reset (fungsi lama tetap ada).
       Rect dipakai draw + klik: 0 Drink, 1 Settings, 2 switch. */
    fn water_geom(&self, x: f32, w: f32) -> (f32, f32, f32, f32, f32) {
        // left_x, left_w, ring_cx, ring_cy, ring_r
        if self.page_full {
            (x + 30.0, 270.0, x + 475.0, 170.0, 77.0)
        } else {
            (x + 40.0, 208.0, x + 351.0, 118.0, 46.0)
        }
    }
    fn water_btn(&self, x: f32, i: usize) -> (f32, f32, f32, f32) {
        let (lx, lw, _, _, _) = self.water_geom(x, 0.0);
        let top = if self.page_full { 92.0 } else { 48.0 };
        match i {
            0 => (lx, top + 90.0, 92.0, 36.0),
            1 => (lx + 100.0, top + 90.0, 92.0, 36.0),
            _ => (lx + lw - 18.0 - 47.0, top + 4.0, 47.0, 27.0),
        }
    }
    fn draw_water(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let goal: u32 = self.full.value("waterGoal").parse().unwrap_or(1500);
        let (lx, lw, cx, cy, r) = self.water_geom(x + slide, w);
        let top = if self.page_full { 92.0 } else { 48.0 };
        let content_w = lw - 18.0;
        let amt_size = if self.page_full { 48.0 } else { 36.0 };
        self.txt(&format!("{:.1}", self.water_ml as f32 / 1000.0), lx, top,
                 90.0, amt_size, true, (1.0, 1.0, 1.0), a);
        self.txt(&format!("/ {:.1} L", goal as f32 / 1000.0),
                 lx + if self.page_full { 86.0 } else { 66.0 }, top + amt_size - 22.0,
                 80.0, 15.0, false, GREY, a);
        // Switch reminder
        let (swx, swy, _, _) = self.water_btn(x + slide, 2);
        let on = self.full.on("waterReminder");
        let (knob_x, prog) = self.toggle_knob(
            "waterReminder-main", swx + 13.5, swx + 33.5, on);
        self.rrect(swx, swy, 47.0, 27.0, 13.5,
                   color(0.28 + (0.04 - 0.28) * prog,
                         0.28 + (0.52 - 0.28) * prog,
                         0.29 + (1.0 - 0.29) * prog, a));
        self.circle(knob_x, swy + 13.5, 11.5,
                    color(1.0, 1.0, 1.0, a), true);
        let pct = (self.water_ml as f32 / goal.max(1) as f32 * 100.0).round() as u32;
        self.txt(&format!("Today · {}%", pct), lx, top + amt_size + 8.0,
                 content_w, 13.0, false, GREY, a);
        let f = (self.water_ml as f32 / goal.max(1) as f32).clamp(0.0, 1.0);
        self.rrect(lx, top + amt_size + 34.0, content_w, 5.0, 2.5,
                   color(0.29, 0.29, 0.31, a));
        if f > 0.0 {
            self.rrect(lx, top + amt_size + 34.0, (content_w * f).max(5.0), 5.0,
                       2.5, color(0.30, 0.70, 1.0, a));
        }
        self.line(lx + lw - 0.5, top, lx + lw - 0.5, top + 146.0, 1.0,
                  color(1.0, 1.0, 1.0, a * 0.14));
        let (bx, by, bw, bh) = self.water_btn(x + slide, 0);
        self.btn("💧 Drink", bx, by, bw, bh, (0.04, 0.24, 0.44), (1.0, 1.0, 1.0), a);
        let (bx, by, bw, bh) = self.water_btn(x + slide, 1);
        self.btn("☰ Settings", bx, by, bw, bh, (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        // Ring kanan: arc proporsional + % tengah (klik +500)
        self.pressable(cx - r, cy - r, r * 2.0, r * 2.0, r,
                       (0.30, 0.70, 1.0));
        self.circle(cx, cy, r, color(0.22, 0.22, 0.24, a), false);
        let steps = (f * 60.0) as i32;
        for i in 0..steps {
            let ang = -std::f32::consts::PI / 2.0
                + (i as f32 / 60.0) * std::f32::consts::TAU;
            self.circle(cx + ang.cos() * r, cy + ang.sin() * r,
                        if self.page_full { 4.5 } else { 3.5 },
                        color(0.30, 0.70, 1.0, a), true);
        }
        self.txt_c(&pct.to_string(), cx - 50.0, cy - 20.0, 100.0,
                   if self.page_full { 36.0 } else { 26.0 }, true,
                   (1.0, 1.0, 1.0), a);
        self.txt_c("💧 %", cx - 50.0, cy + 12.0, 100.0, 12.0, false, GREY, a);
    }

    /* Geometri Shelf satu sumber draw+klik. Normal preview:
       kotak dashed (39,68,416,112) r18 selalu ada; full 680:
       margin 39, kotak melebar + lebih tinggi. */
    fn shelf_geom(&self, x: f32, w: f32) -> (f32, f32, f32, f32) {
        if self.page_full {
            (x + 39.0, 68.0, w - 78.0, (self.h - 72.0 - 68.0).max(112.0))
        } else {
            (x + 39.0, 68.0, 416.0f32.min(w - 78.0), 112.0)
        }
    }
    /* Baris Shelf di bawah kursor yang bisa di-drag-out:
       badan baris saja, bukan tombol copy-path / × / trash.
       Satu sumber untuk hint hover + kursor grab. */
    pub fn shelf_hover_row(&self) -> Option<usize> {
        if self.page != 3 || self.full.all_open || self.full.shelf_confirm
            || self.full.shelf.is_empty() {
            return None;
        }
        let x = (WIN_W as f32 - self.w) / 2.0;
        let (dx, dy, dw, dh) = self.shelf_geom(x, self.w);
        let (mx, my) = self.full.mouse;
        let list_top = dy + 8.0;
        if mx < dx + 14.0 || mx > dx + dw - 14.0
            || my < list_top || my > dy + dh - 8.0 {
            return None;
        }
        // Trash pojok kanan atas bukan area drag.
        if mx >= dx + dw - 38.0 && my <= dy + 38.0 {
            return None;
        }
        let idx = ((my - list_top + self.full.shelf_scroll) / 30.0) as i32;
        if idx < 0 || idx as usize >= self.full.shelf.len() {
            return None;
        }
        let i = idx as usize;
        let rw = dw - 28.0;
        let ctrl = if i == 0 { 112.0 } else { 76.0 };
        let copy_x = dx + 14.0 + rw - ctrl + 6.0;
        if mx >= copy_x && mx <= copy_x + 58.0 {
            return None; // tombol copy-path / hapus
        }
        Some(i)
    }
    fn dashed_rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32,
                    c: D2D1_COLOR_F, sw: f32) {
        // Dash sepanjang tepi lurus + busur sudut (segmen kecil).
        let dash = 7.0;
        let gap = 5.0;
        let mut fx = x + r;
        while fx < x + w - r {
            let e = (fx + dash).min(x + w - r);
            self.line(fx, y, e, y, sw, c);
            self.line(fx, y + h, e, y + h, sw, c);
            fx += dash + gap;
        }
        let mut fy = y + r;
        while fy < y + h - r {
            let e = (fy + dash).min(y + h - r);
            self.line(x, fy, x, e, sw, c);
            self.line(x + w, fy, x + w, e, sw, c);
            fy += dash + gap;
        }
        for (cx, cy, a0) in [(x + r, y + r, std::f32::consts::PI),
                             (x + w - r, y + r, -std::f32::consts::FRAC_PI_2),
                             (x + w - r, y + h - r, 0.0),
                             (x + r, y + h - r, std::f32::consts::FRAC_PI_2)] {
            for i in 0..4 {
                if i % 2 == 1 { continue; }
                let t0 = a0 + i as f32 * std::f32::consts::FRAC_PI_2 / 4.0;
                let t1 = a0 + (i + 1) as f32 * std::f32::consts::FRAC_PI_2 / 4.0;
                self.line(cx + r * t0.cos(), cy + r * t0.sin(),
                          cx + r * t1.cos(), cy + r * t1.sin(), sw, c);
            }
        }
    }
    fn shelf_trash(&self, cx: f32, cy: f32, c: D2D1_COLOR_F) {
        self.line(cx - 7.0, cy - 4.0, cx + 7.0, cy - 4.0, 1.9, c);
        self.line(cx - 3.0, cy - 4.0, cx - 3.0, cy - 7.0, 1.9, c);
        self.line(cx + 3.0, cy - 4.0, cx + 3.0, cy - 7.0, 1.9, c);
        self.line(cx - 3.0, cy - 7.0, cx + 3.0, cy - 7.0, 1.9, c);
        self.line(cx - 5.5, cy - 4.0, cx - 4.5, cy + 8.0, 1.9, c);
        self.line(cx + 5.5, cy - 4.0, cx + 4.5, cy + 8.0, 1.9, c);
        self.line(cx - 4.5, cy + 8.0, cx + 4.5, cy + 8.0, 1.9, c);
        self.line(cx - 2.0, cy - 1.0, cx - 2.0, cy + 5.0, 1.6, c);
        self.line(cx + 2.0, cy - 1.0, cx + 2.0, cy + 5.0, 1.6, c);
    }
    fn shelf_row(&self, path: &str, rx: f32, ry: f32, rw: f32, a: f32,
                 first: bool) {
        // Baris h30 di dalam kotak: ikon ekstensi + nama ellipsis
        // + copy + X. Baris pertama kontrolnya geser kiri trash.
        let (mx, my) = self.full.mouse;
        let hover = mx >= rx && mx <= rx + rw && my >= ry && my <= ry + 30.0;
        if hover {
            self.rrect(rx, ry, rw, 30.0, 10.0, color(1.0, 1.0, 1.0, a * 0.06));
        }
        let name = std::path::Path::new(path).file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string());
        let ext = std::path::Path::new(path).extension()
            .map(|e| e.to_string_lossy().to_uppercase())
            .unwrap_or_else(|| "FILE".into());
        self.rrect(rx + 2.0, ry + 4.0, 34.0, 22.0, 7.0,
                   color(1.0, 0.62, 0.04, a * 0.20));
        self.txt_c(&truncate(&ext, 4), rx + 2.0, ry + 8.0, 34.0, 9.5, true,
                   (1.0, 0.76, 0.20), a);
        let ctrl = if first { 112.0 } else { 76.0 };
        let name_w = (rw - 46.0 - ctrl).max(40.0);
        let mut shown = name.clone();
        while self.measure_text(&shown, 13.5, false) > name_w
            && shown.chars().count() > 4 {
            shown = shown.chars().take(shown.chars().count() - 2)
                .collect::<String>() + "…";
        }
        self.txt(&shown, rx + 44.0, ry + 6.0, name_w, 13.5, false,
                 (1.0, 1.0, 1.0), a);
        let copy_x = rx + rw - ctrl + 6.0;
        self.pressable(copy_x, ry + 1.0, 28.0, 28.0, 14.0,
                       (1.0, 0.62, 0.04));
        self.pressable(copy_x + 30.0, ry + 1.0, 28.0, 28.0, 14.0,
                       (1.0, 0.62, 0.04));
        self.txt_c("⧉", copy_x, ry + 5.0, 28.0, 14.0, false,
                   (0.65, 0.65, 0.67), a);
        self.txt_c("×", copy_x + 30.0, ry + 4.0, 28.0, 16.0, false,
                   (0.65, 0.65, 0.67), a);
    }
    fn draw_shelf(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let (mut dx, mut dy, mut dw, mut dh) = self.shelf_geom(x + slide, w);
        let now = now_tick();
        let drag_over = self.full.shelf_drag_over;
        if drag_over {
            // Preview drag-over: scale 1.035, bg kuning .08, glow.
            let (cx, cy) = (dx + dw / 2.0, dy + dh / 2.0);
            dw *= 1.035; dh *= 1.035;
            dx = cx - dw / 2.0; dy = cy - dh / 2.0;
            self.rrect(dx - 3.0, dy - 3.0, dw + 6.0, dh + 6.0, 21.0,
                       color(1.0, 0.76, 0.20, a * 0.25));
            self.rrect(dx, dy, dw, dh, 18.0, color(1.0, 0.76, 0.20, a * 0.08));
        }
        // Pulse hijau sukses drop (0.8 dtk).
        let pulse = if self.full.shelf_success_at > 0 {
            let el = now.saturating_sub(self.full.shelf_success_at) as f32;
            if el < 800.0 { 1.0 - el / 800.0 } else { 0.0 }
        } else { 0.0 };
        if pulse > 0.0 {
            let grow = (1.0 - pulse) * 6.0;
            self.rrect_stroke(dx - grow, dy - grow, dw + grow * 2.0,
                              dh + grow * 2.0, 18.0 + grow,
                              color(0.19, 0.82, 0.35, a * 0.55 * pulse), 2.0);
        }
        let border = if drag_over {
            color(1.0, 0.76, 0.20, a) // #ffc233
        } else if pulse > 0.0 {
            color(0.19, 0.82, 0.35, a * (0.35 + 0.65 * pulse))
        } else {
            color(1.0, 1.0, 1.0, a * 0.35)
        };
        self.dashed_rrect(dx, dy, dw, dh, 18.0, border, 1.6);
        let clearing = self.full.shelf_clear_at;
        if self.full.shelf.is_empty() && clearing.is_none() {
            // Kosong: ikon ⬇ (bob saat drag-over) + teks preview.
            let bob = if drag_over {
                ((now % 700) as f32 / 700.0 * std::f32::consts::TAU).sin() * 4.0
            } else { 0.0 };
            self.txt_c("⬇", dx, dy + dh / 2.0 - 42.0 + bob, dw, 26.0, true,
                       (1.0, 0.76, 0.20), a);
            let title = if drag_over && self.full.drop_count > 0 {
                format!("Drop {} file{} here", self.full.drop_count,
                        if self.full.drop_count == 1 { "" } else { "s" })
            } else {
                "Drop files here".to_string()
            };
            self.txt_c(&title, dx, dy + dh / 2.0 - 10.0, dw, 15.0,
                       true, (1.0, 1.0, 1.0), a);
            self.txt_c(if drag_over {
                           "Originals unchanged · copy only"
                       } else {
                           "Drag out anytime · click to open or copy"
                       },
                       dx, dy + dh / 2.0 + 12.0, dw, 12.0, false, GREY, a);
        } else {
            // Daftar DI DALAM kotak, scroll, baris h30.
            let list_top = dy + 8.0;
            let list_bottom = dy + dh - 8.0;
            let total = self.full.shelf.len() as f32 * 30.0;
            let max_scroll = (total - (list_bottom - list_top)).max(0.0);
            self.full.shelf_scroll = self.full.shelf_scroll.clamp(0.0, max_scroll);
            let scroll = self.full.shelf_scroll;
            unsafe {
                self.rt.PushAxisAlignedClip(
                    &rect(dx + 6.0, list_top, dw - 12.0, list_bottom - list_top),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            let trash_c = (dx + dw - 23.0, dy + 23.0);
            for (i, path) in self.full.shelf.clone().iter().enumerate() {
                let ry = list_top + i as f32 * 30.0 - scroll;
                if ry + 30.0 < list_top || ry > list_bottom {
                    continue;
                }
                // Vacuum clear-all: berurutan lurus ke trash.
                if let Some(start) = clearing {
                    let el = now.saturating_sub(start) as f32
                        - i as f32 * 60.0;
                    if el > 0.0 {
                        let f = (el / 320.0).clamp(0.0, 1.0);
                        let e = f * f;
                        let rx = dx + 14.0 + (trash_c.0 - 20.0 - (dx + 14.0)) * e;
                        let gy = ry + (trash_c.1 - 15.0 - ry) * e;
                        self.shelf_row(path, rx, gy, (dw - 28.0) * (1.0 - e * 0.85),
                                       a * (1.0 - f), i == 0);
                        continue;
                    }
                }
                // Drop-in baris baru: stagger 70ms, turun+fade.
                let mut off = 0.0f32;
                let mut alpha = a;
                if i < self.full.shelf_new_count && self.full.shelf_new_at > 0 {
                    let el = now.saturating_sub(self.full.shelf_new_at) as f32
                        - i as f32 * 70.0;
                    if el < 0.0 {
                        continue;
                    } else if el < 550.0 {
                        let f = el / 550.0;
                        off = -14.0 * (1.0 - f);
                        alpha = a * f;
                    }
                }
                // Drag-out aktif: baris asal meredup tapi tetap
                // ada (copy, bukan move — mockup ACC).
                if self.full.shelf_ole_started
                    && self.full.shelf_drag_idx == Some(i) {
                    alpha *= 0.45;
                }
                self.shelf_row(path, dx + 14.0, ry + off, dw - 28.0, alpha, i == 0);
            }
            unsafe { self.rt.PopAxisAlignedClip(); }
            // Hint hover drag-out (mockup): tooltip kecil di
            // bawah baris, pindah ke atas bila mentok kotak.
            if !self.full.shelf_ole_started && !self.full.shelf_confirm
                && !drag_over {
                if let Some(i) = self.shelf_hover_row() {
                    let ry = list_top + i as f32 * 30.0 - scroll;
                    let label = "Drag out to another app";
                    let tw = self.measure_text(label, 11.5, false) + 22.0;
                    let (mx, _my) = self.full.mouse;
                    let tx = (mx - tw / 2.0).clamp(dx + 8.0,
                        (dx + dw - tw - 8.0).max(dx + 8.0));
                    let ty = if ry + 64.0 <= dy + dh {
                        ry + 34.0
                    } else {
                        ry - 28.0
                    };
                    self.rrect(tx, ty, tw, 24.0, 8.0,
                               color(0.16, 0.16, 0.18, a * 0.97));
                    self.rrect_stroke(tx, ty, tw, 24.0, 8.0,
                                      color(1.0, 1.0, 1.0, a * 0.18), 1.0);
                    self.txt_c(label, tx, ty + 5.0, tw, 11.5, false,
                               (0.85, 0.85, 0.87), a);
                }
            }
            // Trash 30x30 pojok kanan atas dalam kotak.
            let (mx, my) = self.full.mouse;
            let thov = mx >= dx + dw - 38.0 && mx <= dx + dw - 8.0
                && my >= dy + 8.0 && my <= dy + 38.0;
            self.rrect(dx + dw - 38.0, dy + 8.0, 30.0, 30.0, 10.0,
                       color(1.0, 1.0, 1.0, a * if thov { 0.16 } else { 0.08 }));
            self.shelf_trash(trash_c.0, trash_c.1,
                             color(0.82, 0.82, 0.84, a));
        }
        // Overlay drag-in di atas daftar terisi: banner tengah
        // kotak, daftar tetap terlihat di sekelilingnya.
        if drag_over && !self.full.shelf.is_empty() {
            let label = if self.full.drop_count > 0 {
                format!("Drop {} file{} here · Originals unchanged",
                        self.full.drop_count,
                        if self.full.drop_count == 1 { "" } else { "s" })
            } else {
                "Drop files here · Originals unchanged".to_string()
            };
            let bw = (self.measure_text(&label, 13.0, true) + 36.0)
                .min(dw - 24.0);
            let bx = dx + (dw - bw) / 2.0;
            let by = dy + dh / 2.0 - 19.0;
            self.rrect(bx, by, bw, 38.0, 19.0,
                       color(0.10, 0.10, 0.11, a * 0.96));
            self.rrect_stroke(bx, by, bw, 38.0, 19.0,
                              color(1.0, 0.76, 0.20, a), 1.4);
            self.txt_c(&label, bx, by + 11.0, bw, 13.0, true,
                       (1.0, 1.0, 1.0), a);
        }
        // Ghost vacuum hapus satu baris: lurus ke trash, tanpa muter.
        let trash_c = (dx + dw - 23.0, dy + 23.0);
        for (path, start, from_y) in self.full.shelf_ghosts.clone() {
            let el = now.saturating_sub(start) as f32;
            let f = (el / 320.0).clamp(0.0, 1.0);
            let e = f * f;
            let rx = dx + 14.0 + (trash_c.0 - 20.0 - (dx + 14.0)) * e;
            let gy = from_y + (trash_c.1 - 15.0 - from_y) * e;
            self.shelf_row(&path, rx, gy, (dw - 28.0) * (1.0 - e * 0.85),
                           a * (1.0 - f), false);
        }
        // Konfirmasi Clear/Cancel di dalam kotak.
        if self.full.shelf_confirm {
            let cw = 340.0f32.min(dw - 32.0);
            let cx0 = dx + (dw - cw) / 2.0;
            let cy0 = dy + dh / 2.0 - 26.0;
            self.rrect(cx0, cy0, cw, 52.0, 16.0, color(0.13, 0.13, 0.15, a * 0.98));
            self.txt("Clear all files from Shelf?", cx0 + 16.0, cy0 + 16.0,
                     cw - 170.0, 13.5, true, (1.0, 1.0, 1.0), a);
            self.btn("Clear", cx0 + cw - 152.0, cy0 + 11.0, 68.0, 30.0,
                     (1.0, 0.27, 0.23), (1.0, 1.0, 1.0), a);
            self.btn("Cancel", cx0 + cw - 76.0, cy0 + 11.0, 68.0, 30.0,
                     (0.20, 0.20, 0.22), (1.0, 1.0, 1.0), a);
        }
    }

    /* Geometri Todo 3 kolom preview satu sumber draw+klik.
       Normal 840: kiri x34 w232, panel tengah 244, kalender
       kanan 252 tanpa kartu; minimize -> rail 44, panel ~452.
       Full 680: kolom dikompres proporsional. */
    fn todo_geom(&self, x: f32, w: f32) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
        // (left_x,left_w,mid_x,mid_w,cal_x,cal_w,top,bottom)
        let top = 56.0;
        let bottom = (self.h - 72.0).max(top + 120.0);
        if w >= 800.0 {
            let mid_w = if self.full.todo_cal_min { 452.0 } else { 244.0 };
            let cal_w = if self.full.todo_cal_min { 44.0 } else { 252.0 };
            (x + 34.0, 232.0, x + 284.0, mid_w,
             x + w - 34.0 - cal_w, cal_w, top, bottom)
        } else {
            let cal_w = if self.full.todo_cal_min { 44.0 } else { 214.0 };
            let mid_x = x + 186.0;
            let cal_x = x + w - 24.0 - cal_w;
            (x + 24.0, 150.0, mid_x, (cal_x - 12.0 - mid_x).max(160.0),
             cal_x, cal_w, top, bottom)
        }
    }
    fn todo_ensure(&mut self) {
        if self.full.todo_selected == 0 {
            self.full.todo_selected = today_days();
        }
        if self.full.todo_cal_ym == (0, 0) {
            let (y, m, _) = civil_from_days(self.full.todo_selected);
            self.full.todo_cal_ym = (y, m);
        }
    }
    fn draw_todo(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        self.todo_ensure();
        let (lx, lw, mx0, mw, cal_x, cal_w, top, bottom) =
            self.todo_geom(x + slide, w);
        let sel = self.full.todo_selected;
        let today = today_days();
        let all_day: Vec<usize> = self.todos.iter().enumerate()
            .filter(|(_, t)| t.2 == sel).map(|(i, _)| i).collect();
        let done = all_day.iter().filter(|&&i| self.todos[i].0).count();
        let day: Vec<usize> = all_day.iter().cloned()
            .filter(|&i| self.full.on("todoShowDone") || !self.todos[i].0)
            .collect();
        // Kiri: count 44px done/total tanggal terpilih.
        self.txt(&format!("{}/{}", done, all_day.len()), lx, top, lw - 44.0,
                 44.0, true, (1.0, 1.0, 1.0), a);
        // Tombol kalender lingkaran 34 + titik biru.
        let bc = (lx + lw - 17.0, top + 22.0);
        self.circle(bc.0, bc.1, 17.0, color(0.17, 0.17, 0.18, a), true);
        self.dock_icon(11, bc.0, bc.1, color(1.0, 1.0, 1.0, a));
        self.circle(bc.0 + 12.0, bc.1 - 12.0, 4.5,
                    color(0.04, 0.52, 1.0, a), true);
        let sub = if sel == today {
            "Task Done Today".to_string()
        } else {
            let (_, m, d) = civil_from_days(sel);
            const MON: [&str; 12] = ["January", "February", "March", "April",
                "May", "June", "July", "August", "September", "October",
                "November", "December"];
            format!("Tasks {} {}", d, MON[((m - 1) as usize).min(11)])
        };
        self.txt(&sub, lx, top + 56.0, lw, 14.0, false, GREY, a);
        // Pill Add Task / Edit Task.
        let add_w = if lw > 180.0 { 108.0 } else { 76.0 };
        self.btn_icon(0, if lw > 180.0 { "Add Task" } else { "Add" },
                 if lw > 180.0 { 58.0 } else { 30.0 },
                 lx, top + 84.0, add_w, 32.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        let edit_on = self.full.todo_sel.is_some() || self.full.todo_edit.is_some();
        self.btn_icon(1, if lw > 180.0 { "Edit Task" } else { "Edit" },
                 if lw > 180.0 { 56.0 } else { 32.0 },
                 lx + add_w + 9.0, top + 84.0, add_w, 32.0,
                 (0.17, 0.17, 0.18),
                 if edit_on { (1.0, 1.0, 1.0) } else { (0.45, 0.45, 0.47) }, a);
        // Week/Month toggle (di bawah pill, kiri).
        let wy = top + 126.0;
        self.rrect(lx, wy, 128.0, 28.0, 14.0, color(0.17, 0.17, 0.18, a));
        for (i, label) in ["Week", "Month"].iter().enumerate() {
            self.pressable(lx + 3.0 + i as f32 * 62.0, wy + 3.0,
                           60.0, 22.0, 11.0, (0.19, 0.82, 0.35));
            let on = self.full.todo_week == (i == 0);
            if on {
                self.rrect(lx + 3.0 + i as f32 * 62.0, wy + 3.0, 60.0, 22.0,
                           11.0, color(0.28, 0.28, 0.30, a));
            }
            self.txt_c(label, lx + 3.0 + i as f32 * 62.0, wy + 7.0, 60.0,
                       12.5, true,
                       if on { (1.0, 1.0, 1.0) } else { (0.78, 0.78, 0.80) }, a);
        }
        // Panel tengah #1c1c1e r22.
        self.rrect(mx0, top, mw, bottom - top, 22.0,
                   color(0.110, 0.110, 0.118, a));
        let font = if self.full.todo_cal_min { 16.5 } else { 14.5 };
        let pad = 12.0;
        let list_top = top + 10.0;
        let list_bottom = bottom - 10.0;
        // Tinggi baris: inline edit/add 46, tugas wrap+16.
        let mut heights: Vec<f32> = Vec::new();
        if self.full.todo_adding {
            heights.push(46.0);
        }
        for &i in &day {
            if self.full.todo_edit == Some(i) {
                heights.push(46.0);
            } else {
                heights.push(self.wrap_height(&self.todos[i].1,
                                              mw - pad * 2.0 - 62.0, font, false)
                             + 16.0);
            }
        }
        let total: f32 = heights.iter().sum();
        let max_scroll = (total - (list_bottom - list_top)).max(0.0);
        self.full.page_scroll = self.full.page_scroll.clamp(0.0, max_scroll);
        let scroll = self.full.page_scroll;
        if day.is_empty() && !self.full.todo_adding {
            self.txt_c("☑", mx0, top + (bottom - top) / 2.0 - 34.0, mw,
                       22.0, false, GREY, a);
            self.txt_c("No tasks.", mx0, top + (bottom - top) / 2.0 - 4.0, mw,
                       if self.full.todo_cal_min { 16.0 } else { 14.0 },
                       false, GREY, a);
        } else {
            unsafe {
                self.rt.PushAxisAlignedClip(
                    &rect(mx0 + 4.0, list_top, mw - 8.0, list_bottom - list_top),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            let (hmx, hmy) = self.full.mouse;
            let mut cy = list_top - scroll;
            let mut hi = 0usize;
            if self.full.todo_adding {
                self.rrect(mx0 + pad, cy, mw - pad * 2.0, 42.0, 12.0,
                           color(0.19, 0.82, 0.35, a * 0.10));
                self.input_box(&self.full.todo_input.clone(),
                               "Type a task, press Enter…", "todo",
                               mx0 + pad + 4.0, cy + 3.0, mw - pad * 2.0 - 8.0,
                               36.0, a);
                cy += heights[hi]; hi += 1;
            }
            for &i in &day {
                let rh = heights[hi]; hi += 1;
                if cy + rh < list_top || cy > list_bottom {
                    cy += rh;
                    continue;
                }
                if self.full.todo_edit == Some(i) {
                    self.rrect(mx0 + pad, cy, mw - pad * 2.0, 42.0, 12.0,
                               color(0.19, 0.82, 0.35, a * 0.10));
                    self.input_box(&self.full.todo_input.clone(),
                                   "Type a task, press Enter…", "todo",
                                   mx0 + pad + 4.0, cy + 3.0, mw - pad * 2.0 - 8.0,
                                   36.0, a);
                    cy += rh;
                    continue;
                }
                let (is_done, task, _) = self.todos[i].clone();
                let rx = mx0 + pad;
                let rw = mw - pad * 2.0;
                let hover = hmx >= rx && hmx <= rx + rw
                    && hmy >= cy && hmy <= cy + rh;
                if is_done {
                    // Done: bg hijau alpha preview.
                    self.rrect(rx, cy, rw, rh - 4.0, 12.0,
                               color(0.19, 0.82, 0.35, a * 0.16));
                } else if hover || self.full.todo_sel == Some(i) {
                    self.rrect(rx, cy, rw, rh - 4.0, 12.0,
                               color(1.0, 1.0, 1.0, a * 0.06));
                }
                // Check biru preview.
                self.pressable(rx + 4.0, cy + rh / 2.0 - 16.0,
                               32.0, 32.0, 16.0, (0.04, 0.52, 1.0));
                if hover {
                    self.pressable(rx + rw - 38.0, cy + rh / 2.0 - 16.0,
                                   32.0, 32.0, 16.0, (1.0, 0.27, 0.23));
                }
                let check_r = if self.full.todo_cal_min { 12.0 } else { 10.5 };
                let ccx = rx + 10.0 + check_r;
                let ccy = cy + rh / 2.0 - 2.0;
                if is_done {
                    self.circle(ccx, ccy, check_r, color(0.04, 0.52, 1.0, a), true);
                    self.line(ccx - 5.0, ccy, ccx - 1.5, ccy + 4.0, 2.2,
                              color(1.0, 1.0, 1.0, a));
                    self.line(ccx - 1.5, ccy + 4.0, ccx + 6.0, ccy - 5.0, 2.2,
                              color(1.0, 1.0, 1.0, a));
                } else {
                    self.circle(ccx, ccy, check_r,
                                color(0.56, 0.56, 0.58, a), false);
                }
                self.text_wrap(&task, rx + 16.0 + check_r * 2.0, cy + 8.0,
                               rw - 62.0, font, false,
                               color(1.0, 1.0, 1.0, a));
                if hover {
                    self.txt_c("×", rx + rw - 34.0, cy + rh / 2.0 - 12.0,
                               28.0, 17.0, false, (0.78, 0.78, 0.80), a);
                }
                cy += rh;
            }
            unsafe { self.rt.PopAxisAlignedClip(); }
        }
        // Kalender kanan / rail minimize.
        if self.full.todo_cal_min {
            self.rrect(cal_x, top, cal_w, bottom - top, 14.0,
                       color(0.17, 0.17, 0.18, a));
            self.dock_icon(11, cal_x + cal_w / 2.0, top + 24.0,
                           color(0.78, 0.78, 0.80, a));
            // Label Calendar vertikal.
            for (i, ch) in "Calendar".chars().enumerate() {
                self.txt_c(&ch.to_string(), cal_x, top + 44.0 + i as f32 * 15.0,
                           cal_w, 11.5, false, (0.78, 0.78, 0.80), a);
            }
        } else {
            self.line(cal_x - 11.0, top, cal_x - 11.0, bottom, 1.0,
                      color(1.0, 1.0, 1.0, a * 0.12));
            let (cy_y, cy_m) = self.full.todo_cal_ym;
            const MONTHS: [&str; 12] = ["January", "February", "March",
                "April", "May", "June", "July", "August", "September",
                "October", "November", "December"];
            self.txt(&format!("{} {}", MONTHS[((cy_m - 1) as usize).min(11)], cy_y),
                     cal_x, top, cal_w - 84.0, 16.0, true, (1.0, 1.0, 1.0), a);
            for (i, g) in ["–", "‹", "›"].iter().enumerate() {
                self.txt_c(g, cal_x + cal_w - 84.0 + i as f32 * 28.0, top - 2.0,
                           28.0, 19.0, false, (0.78, 0.78, 0.80), a);
            }
            let cell = cal_w / 7.0;
            let labels: [&str; 7] = if self.full.value("weekStart") == "sunday" {
                ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
            } else {
                ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            };
            for (i, d) in labels.iter().enumerate() {
                self.txt_c(d, cal_x + i as f32 * cell, top + 28.0, cell,
                           11.0, false, GREY, a);
            }
            let first = days_from_civil(cy_y, cy_m, 1);
            let wk_off = if self.full.value("weekStart") == "sunday" { 4 } else { 3 };
            let grid_start = if self.full.todo_week {
                sel - (sel + wk_off).rem_euclid(7)
            } else {
                first - (first + wk_off).rem_euclid(7)
            };
            let rows = if self.full.todo_week { 1 } else { 6 };
            let row_h = if self.full.todo_week { 34.0 } else { 25.0 };
            for n in 0..rows * 7 {
                let date = grid_start + n as i64;
                let (_, dm, dd) = civil_from_days(date);
                let cx = cal_x + (n % 7) as f32 * cell + cell / 2.0;
                let cyy = top + 52.0 + (n / 7) as f32 * row_h + row_h / 2.0;
                let is_today = date == today;
                let is_sel = date == sel;
                if is_today {
                    self.circle(cx, cyy, 12.5, color(0.188, 0.820, 0.345, a), true);
                } else if is_sel {
                    self.circle(cx, cyy, 12.5, color(0.17, 0.17, 0.18, a), true);
                    self.circle(cx, cyy, 12.5, color(0.188, 0.820, 0.345, a), false);
                }
                let tc = if is_today {
                    (1.0, 1.0, 1.0)
                } else if dm != cy_m && !self.full.todo_week {
                    (0.28, 0.28, 0.29)
                } else {
                    (0.90, 0.90, 0.92)
                };
                self.txt_c(&dd.to_string(), cx - cell / 2.0, cyy - 8.0, cell,
                           13.0, is_today, tc, a);
                if self.todos.iter().any(|t| t.2 == date) {
                    self.circle(cx, cyy + 10.0, 2.0,
                                if is_today { color(1.0, 1.0, 1.0, a) }
                                else { color(1.0, 0.84, 0.04, a) }, true);
                }
            }
        }
    }

    pub fn draw_month(&self, x: f32, y: f32, w: f32, a: f32) {
        let (year, month, day, _, _) = today_ymd();
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May",
            "June", "July", "August", "September", "October", "November", "December"];
        self.card(x, y, w, 196.0, a);
        self.txt_c(&format!("{} {}", MONTHS[(month - 1) as usize], year),
                   x, y + 12.0, w, 15.0, true, (1.0, 1.0, 1.0), a);
        let cell = (w - 24.0) / 7.0;
        for (i, d) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
            self.txt_c(d, x + 12.0 + i as f32 * cell, y + 38.0, cell, 10.5, false, GREY, a);
        }
        // Hari pertama bulan (Senin=0): 1970-01-01 Kamis.
        let first = days_from_civil(year, month, 1);
        let start_col = ((first + 3).rem_euclid(7)) as usize;
        let next = if month == 12 { days_from_civil(year + 1, 1, 1) }
                   else { days_from_civil(year, month + 1, 1) };
        let days = (next - first) as i64;
        for d in 1..=days {
            let idx = start_col + (d - 1) as usize;
            let cx = x + 12.0 + (idx % 7) as f32 * cell + cell / 2.0;
            let cy = y + 66.0 + (idx / 7) as f32 * 24.0;
            if d == day {
                self.circle(cx, cy + 7.0, 11.0, color(0.04, 0.52, 1.0, a), true);
            }
            self.txt_c(&d.to_string(), cx - cell / 2.0, cy, cell, 12.0, d == day,
                       if d == day { (1.0, 1.0, 1.0) } else { (0.85, 0.85, 0.87) }, a);
        }
    }

    fn week_card(&self, x: f32, y: f32, w: f32, h: f32, a: f32, dots: bool) {
        self.card(x, y, w, h, a);
        let (year, month, day, _, _) = today_ymd();
        let today = days_from_civil(year, month, day);
        let monday = today - (today + 3).rem_euclid(7);
        let (_, m1, d1) = civil_from_days(monday);
        let (_, m2, d2) = civil_from_days(monday + 6);
        const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun",
            "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        self.txt("This Week", x + 16.0, y + 12.0, 140.0, 15.0, true, (1.0, 1.0, 1.0), a);
        self.txt_r(&format!("{} {} – {} {}", d1, MON[(m1 - 1) as usize],
                            d2, MON[(m2 - 1) as usize]),
                   x + w - 130.0, y + 14.0, 114.0, 11.5, false, GREY, a);
        let cell = (w - 24.0) / 7.0;
        for i in 0..7i64 {
            let (_, _, dd) = civil_from_days(monday + i);
            let cx = x + 12.0 + i as f32 * cell + cell / 2.0;
            self.txt_c(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i as usize],
                       cx - cell / 2.0, y + 42.0, cell, 10.5, false, GREY, a);
            let is_today = monday + i == today;
            if is_today {
                self.circle(cx, y + 72.0, 13.0, color(0.04, 0.52, 1.0, a), true);
            }
            self.txt_c(&dd.to_string(), cx - cell / 2.0, y + 64.0, cell, 13.0,
                       is_today, (1.0, 1.0, 1.0), a);
            if dots && is_today && self.todos.iter().any(|t| !t.0 && t.2 == today) {
                self.circle(cx, y + 92.0, 2.5, color(0.19, 0.82, 0.35, a), true);
            }
        }
        let open: Vec<&String> = self.todos.iter().filter(|t| !t.0 && t.2 == today).map(|t| &t.1).collect();
        self.line(x + 16.0, y + h - 52.0, x + w - 16.0, y + h - 52.0, 1.0,
                  color(1.0, 1.0, 1.0, a * 0.10));
        self.txt(&format!("{} task{} today", open.len(),
                          if open.len() == 1 { "" } else { "s" }),
                 x + 16.0, y + h - 44.0, w - 32.0, 13.5, true, (1.0, 1.0, 1.0), a);
        let next = if !self.todos.iter().any(|t| t.2 == today) {
            "No tasks today.".to_string()
        } else if let Some(t) = open.last() {
            format!("Next: {}", truncate(t, 34))
        } else {
            "All tasks done today.".to_string()
        };
        self.txt(&next, x + 16.0, y + h - 24.0, w - 32.0, 12.5, false, GREY, a);
    }

    fn weather_card(&self, x: f32, y: f32, w: f32, h: f32, a: f32) {
        self.rrect(x, y, w, h, 18.0, color(0.11, 0.23, 0.37, a));
        let (year, month, day, _, _) = today_ymd();
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May",
            "June", "July", "August", "September", "October", "November", "December"];
        const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday",
            "Friday", "Saturday", "Sunday"];
        let dow = ((days_from_civil(year, month, day) + 3).rem_euclid(7)) as usize;
        let (icon, cond) = match self.full.weather {
            Some((_, _, _, code)) => weather_label(code),
            None => ("☀", self.full.weather_state),
        };
        self.txt(&format!("{icon} Pringsewu"), x + 16.0, y + 12.0, w - 32.0,
                 13.0, true, (0.81, 0.90, 1.0), a);
        self.txt(&day.to_string(), x + 16.0, y + 34.0, 70.0, 34.0, true,
                 (1.0, 1.0, 1.0), a);
        self.txt(&format!("{} {}", MONTHS[(month - 1) as usize], year),
                 x + 76.0, y + 42.0, w - 92.0, 15.0, true, (1.0, 1.0, 1.0), a);
        self.txt(DAYS[dow], x + 76.0, y + 62.0, w - 92.0, 12.5, false,
                 (0.66, 0.78, 0.91), a);
        self.txt(cond, x + 16.0, y + 86.0, w - 32.0, 13.5, false, (0.81, 0.90, 1.0), a);
        let conv = |t: f32| if self.full.value("tempUnit") == "f" {
            t * 9.0 / 5.0 + 32.0
        } else { t };
        let (temp, hl) = match self.full.weather {
            Some((t, hi, lo, _)) => (format!("{:.0}°", conv(t)),
                                     format!("H {:.0}° · L {:.0}°", conv(hi), conv(lo))),
            None => ("—°".into(), "H — · L —".into()),
        };
        self.txt(&temp, x + 16.0, y + h - 62.0, 90.0, 26.0, true, (1.0, 1.0, 1.0), a);
        self.txt(&hl, x + 96.0, y + h - 52.0, w - 112.0, 12.5, false,
                 (0.66, 0.78, 0.91), a);
        let (pct, charging) = battery();
        let batt = match pct {
            Some(p) if charging => format!("Battery {p}% · Charging"),
            Some(p) => format!("Battery {p}%"),
            None => "Battery —".into(),
        };
        self.txt(&batt, x + 16.0, y + h - 26.0, w - 32.0, 11.5, false,
                 (0.56, 0.73, 0.87), a);
    }

    fn draw_widgets(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let pad = if self.page_full { 24.0 } else { 40.0 };
        let gap = 12.0;
        let cw = (w - pad * 2.0 - gap) / 2.0;
        let cy = 52.0;
        let ch = self.content_bottom() - cy;
        self.widget_card(&self.full.value("widgetLeft"), x + pad + slide, cy, cw, ch, a);
        self.widget_card(&self.full.value("widgetRight"),
                         x + pad + cw + gap + slide, cy, cw, ch, a);
    }

    fn draw_prayer(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let pad = 34.0;
        let gap = 14.0;
        let left_w = (w - pad * 2.0 - gap) * 0.55;
        let right_w = w - pad * 2.0 - gap - left_w;
        let cy = 52.0;
        let ch = self.content_bottom() - cy;
        self.card(x + pad + slide, cy, left_w, ch, a);
        self.card(x + pad + left_w + gap + slide, cy, right_w, ch, a);
        let lx = x + pad + 18.0 + slide;
        self.txt("NEXT PRAYER", lx, cy + 14.0, left_w - 36.0, 10.5, true, GREY, a);
        let (next_name, next_time, countdown, frac, prev_min, next_min) = self.next_prayer();
        self.txt(&next_name, lx, cy + 30.0, left_w - 36.0, 27.0, true,
                 (1.0, 1.0, 1.0), a);
        self.txt(&next_time, lx, cy + 64.0, 120.0, 19.0, true, (1.0, 1.0, 1.0), a);
        self.txt(&countdown, lx, cy + 88.0, left_w - 36.0, 13.0, false,
                 (0.78, 0.78, 0.80), a);
        // Arc persis preview: svg viewBox 280x96, path
        // M18 86 Q140 -42 262 86, horizon y86, track/done
        // stroke 3 (#64d2ff), sun r6.5 #ffd60a (malam #a7c7e7),
        // milestone jam HH.00 label 11.5 radial offset 15.
        // SEMUA ukuran viewBox diskala `sc` seperti SVG
        // preserveAspectRatio meet: normal sc=min(259,9/280,
        // 80/96)=0,833 sehingga font label efektif 9,6px dan
        // lebar teks "05.00" 25,2px (terukur render preview
        // 09:13, jarak antar-label 31-37px, tidak tabrakan).
        // Dulu font/dot/sun/stroke tidak diskala (11,5px,
        // teks +-34px) sehingga label menumpuk/berantakan.
        // Expand preview height:auto -> sc = inner_w/280.
        {
            let inner_w = left_w - 36.0;
            let sc = if self.page_full { inner_w / 280.0 }
                     else { (inner_w / 280.0).min(80.0 / 96.0) };
            let ox = lx + (inner_w - 280.0 * sc) / 2.0;
            let oy = cy + ch - 28.0 - 96.0 * sc - 2.0;
            let qpt = |t: f32| {
                let u = 1.0 - t;
                (ox + (u*u*18.0 + 2.0*u*t*140.0 + t*t*262.0) * sc,
                 oy + (u*u*86.0 + 2.0*u*t*(-42.0) + t*t*86.0) * sc)
            };
            self.line(ox + 10.0*sc, oy + 86.0*sc, ox + 270.0*sc, oy + 86.0*sc,
                      1.5 * sc, color(1.0,1.0,1.0,a*0.14));
            for i in 0..60 {
                let (x1,y1) = qpt(i as f32/60.0);
                let (x2,y2) = qpt((i+1) as f32/60.0);
                let done = (i as f32 + 0.5)/60.0 <= frac;
                self.line(x1,y1,x2,y2,3.0 * sc,
                    if done { color(0.392,0.824,1.0,a) }
                    else { color(1.0,1.0,1.0,a*0.16) });
            }
            // Milestone jam (step 60, span>8 jam step 120).
            // Kumpulkan dulu, lalu jaga jarak antar-label
            // (rect teks terukur + gap 3px) supaya tidak ada
            // yang tabrakan di span terpanjang (Fajr->Dhuhr
            // 8 label, Isha->Fajr 9 label).
            let span = (next_min - prev_min).max(1.0);
            let step = if span > 480.0 { 120.0 } else { 60.0 };
            let font = 11.5 * sc;
            let mut marks: Vec<(f32, f32, f32, f32, String, f32)> = Vec::new();
            let mut t = ((prev_min + 1.0) / step).ceil() * step;
            while t < next_min {
                let f = (t - prev_min) / span;
                let (px,py) = qpt(f);
                let vx = (px - ox)/sc - 140.0;
                let vy = (py - oy)/sc - 86.0;
                let dist = (vx*vx + vy*vy).sqrt().max(1.0);
                let lx2 = ((px - ox)/sc + vx/dist*15.0).clamp(22.0, 258.0);
                let ly2 = ((py - oy)/sc + vy/dist*15.0).clamp(13.0, 82.0);
                let hh = (((t/60.0).floor() as i32 % 24) + 24) % 24;
                let label = format!("{hh:02}.00");
                let tw = self.measure_text(&label, font, true);
                marks.push((px, py, ox + lx2*sc, oy + ly2*sc, label, tw));
                t += step;
            }
            for i in 1..marks.len() {
                let (prev_cx, prev_cy, prev_w) =
                    (marks[i-1].2, marks[i-1].3, marks[i-1].5);
                let need = prev_cx + (prev_w + marks[i].5) / 2.0 + 3.0;
                if (marks[i].3 - prev_cy).abs() < font * 1.25
                    && marks[i].2 < need {
                    marks[i].2 = need.min(ox + 258.0 * sc);
                }
            }
            for (px, py, cx2, base_y, label, _tw) in &marks {
                // Dot preview: r2.7 fill .78 stroke 1 rgba(0,0,0,.55).
                self.circle(*px, *py, 3.2 * sc,
                            color(0.0,0.0,0.0,a*0.55), true);
                self.circle(*px, *py, 2.7 * sc,
                            color(1.0,1.0,1.0,a*0.78), true);
                // Halo label preview: paint-order stroke 3
                // viewBox (#1f1f21 .92) -> offset 1,25px.
                let top = base_y - font * 0.82;
                let halo = 1.5 * sc;
                for (dx, dy) in [(-halo,0.0),(halo,0.0),(0.0,-halo),(0.0,halo),
                                 (-halo*0.7,-halo*0.7),(halo*0.7,-halo*0.7),
                                 (-halo*0.7,halo*0.7),(halo*0.7,halo*0.7)] {
                    self.txt_c(label, cx2 - 22.0 + dx, top + dy, 44.0,
                               font, true, (0.122,0.122,0.129), a*0.92);
                }
                self.txt_c(label, cx2 - 22.0, top, 44.0,
                           font, true, (1.0,1.0,1.0), a*0.82);
            }
            let (sx,sy) = qpt(frac);
            let night = next_name.starts_with("Fajr");
            let sun = if night { (0.655,0.780,0.906) } else { (1.0,0.839,0.039) };
            self.circle(sx, sy, 9.0 * sc, color(sun.0,sun.1,sun.2,a*0.30), true);
            self.circle(sx, sy, 6.5 * sc, color(sun.0,sun.1,sun.2,a), true);
        }
        self.txt(&self.full.value("prayerCity"), lx, cy + ch - 28.0,
                 left_w - 36.0, 12.0, false, GREY, a);
        // Daftar hari ini
        let rx = x + pad + left_w + gap + 18.0 + slide;
        self.txt("TODAY", rx, cy + 14.0, right_w - 36.0, 10.5, true, GREY, a);
        let (_, _, _, hh, mm) = today_ymd();
        let now_min = hh as i32 * 60 + mm as i32;
        let mut ry = cy + 38.0;
        if self.full.prayer.is_empty() {
            self.txt("Loading prayer times…", rx, ry, right_w - 36.0, 13.0,
                     false, GREY, a);
        }
        for (name, time) in self.full.prayer.clone() {
            let tmin = parse_hhmm(&time);
            let is_next = name == next_name.trim_end_matches(" (tomorrow)");
            let passed = tmin.map(|t| t <= now_min).unwrap_or(false) && !is_next;
            if is_next {
                self.rrect(rx - 9.0, ry - 4.0, right_w - 18.0, 30.0, 10.0,
                           color(0.39, 0.82, 1.0, a * 0.16));
            }
            let alpha = if passed { a * 0.38 } else { a };
            self.txt(&name, rx, ry, 110.0, 13.5, true,
                     if is_next { (0.39, 0.82, 1.0) } else { (1.0, 1.0, 1.0) }, alpha);
            self.txt_r(&time, rx + right_w - 108.0, ry, 72.0, 13.5, true,
                       (1.0, 1.0, 1.0), alpha);
            ry += 34.0;
        }
        self.txt(&format!("{} · Kemenag method", self.full.value("prayerCity")),
                 rx, cy + ch - 28.0, right_w - 36.0, 11.0, false, GREY, a);
    }

    pub fn next_prayer(&self) -> (String, String, String, f32, f32, f32) {
        if self.full.prayer.is_empty() {
            return ("Loading…".into(), "—".into(),
                    "Loading prayer times…".into(), 0.0, 0.0, 60.0);
        }
        let (_, _, _, hh, mm) = today_ymd();
        let now_min = hh as f32 * 60.0 + mm as f32;
        let times: Vec<(String, String, f32)> = self.full.prayer.iter()
            .filter_map(|(n, t)| parse_hhmm(t).map(|m| (n.clone(), t.clone(), m as f32)))
            .collect();
        for (i, (name, time, t)) in times.iter().enumerate() {
            if *t > now_min {
                let prev = if i == 0 { times.last().map(|x| x.2 - 1440.0).unwrap_or(0.0) }
                           else { times[i - 1].2 };
                let frac = ((now_min - prev) / (t - prev).max(1.0)).clamp(0.0, 1.0);
                return (name.clone(), time.clone(),
                        fmt_countdown((t - now_min) as i32), frac, prev, *t);
            }
        }
        let (name, time, t) = &times[0];
        let prev = times.last().map(|x| x.2).unwrap_or(0.0);
        let frac = ((now_min - prev) / (t + 1440.0 - prev).max(1.0)).clamp(0.0, 1.0);
        (format!("{name} (tomorrow)"), time.clone(),
         fmt_countdown((t + 1440.0 - now_min) as i32), frac, prev, t + 1440.0)
    }

    fn draw_today(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let pad = 34.0;
        let gap = 12.0;
        let left_w = (w - pad * 2.0 - gap) * 0.535;
        let right_w = w - pad * 2.0 - gap - left_w;
        let cy = 52.0;
        let ch = self.content_bottom() - cy;
        self.card(x + pad + slide, cy, left_w, ch, a);
        let lx = x + pad + 16.0 + slide;
        self.txt("Notifications", lx, cy + 12.0, 160.0, 15.0, true, (1.0, 1.0, 1.0), a);
        let groups = self.notif_groups_full();
        if !self.history.is_empty() {
            self.txt_r(&format!("{} · {} {}", self.history.len(), groups.len(),
                                if groups.len() == 1 { "app" } else { "apps" }),
                       lx + left_w - 150.0, cy + 14.0, 118.0, 11.5, false, GREY, a);
        }
        if groups.is_empty() {
            self.txt("No notifications yet.", lx, cy + 48.0, left_w - 32.0,
                     13.0, false, GREY, a);
        } else {
            let mut gy = cy + 42.0;
            for (app, items) in groups.iter().take(2) {
                self.rrect(lx, gy, left_w - 32.0, 48.0, 14.0,
                           color(1.0, 1.0, 1.0, a * 0.055));
                self.draw_notif_icon(&items[0], lx + 9.0, gy + 9.0, 30.0, a);
                self.txt(app, lx + 48.0, gy + 7.0, left_w - 140.0, 13.0, true,
                         (1.0, 1.0, 1.0), a);
                let snippet = if self.full.on("notifPreview") {
                    [items[0].title.clone(), items[0].body.clone()]
                        .into_iter().filter(|t| !t.is_empty())
                        .collect::<Vec<_>>().join(": ")
                } else {
                    "New notification".to_string()
                };
                self.txt(&truncate(&snippet, 44), lx + 48.0, gy + 26.0,
                         left_w - 140.0, 11.5, false, (0.65, 0.65, 0.68), a);
                self.txt_r(&fmt_notif_time(items[0].created),
                           lx + left_w - 96.0, gy + 9.0, 56.0, 11.0, false, GREY, a);
                if items.len() > 1 {
                    self.rrect(lx + left_w - 62.0, gy + 26.0, 22.0, 16.0, 8.0,
                               color(1.0, 1.0, 1.0, a * 0.14));
                    self.txt_c(&items.len().to_string(), lx + left_w - 62.0, gy + 28.0,
                               22.0, 10.5, true, (1.0, 1.0, 1.0), a);
                }
                gy += 56.0;
            }
            if groups.len() > 2 {
                self.txt(&format!("+{} more apps in Notifications", groups.len() - 2),
                         lx, gy + 2.0, left_w - 32.0, 12.0, false, GREY, a);
            }
        }
        self.btn("View history", lx, cy + ch - 46.0, left_w - 32.0, 34.0,
                 (0.20, 0.20, 0.22), (1.0, 1.0, 1.0), a);
        self.week_card(x + pad + left_w + gap + slide, cy, right_w, ch, a, false);
    }

    fn draw_timer(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        // Normal naik 8px: caption 226..244 -> 218..236, dock 242.
        let yo = if self.page_full { self.full_y() / 2.0 } else { -8.0 };
        let left = self.full.timer_left.max(0.0);
        self.txt_c(&format!("{}:{:02}", (left / 60.0) as u32, (left % 60.0) as u32),
                   x + slide, if self.page_full { 70.0 } else { 56.0 + yo }, w,
                   if self.page_full { 72.0 } else { 52.0 }, true, (1.0, 1.0, 1.0), a);
        let f = if self.full.timer_total > 0.0 {
            (1.0 - left / self.full.timer_total).clamp(0.0, 1.0)
        } else { 0.0 };
        self.rrect(x + 26.0, 122.0 + yo, w - 52.0, 6.0, 3.0, color(0.17, 0.17, 0.18, a));
        if f > 0.0 {
            self.rrect(x + 26.0, 122.0 + yo, ((w - 52.0) * f).max(6.0), 6.0, 3.0,
                       page_color(10, a));
        }
        // Preset + custom
        let presets = ["1m", "5m", "10m", "15m", "30m"];
        let mut px = x + w / 2.0 - 196.0 + slide;
        for label in presets {
            self.btn(label, px, 142.0 + yo, 52.0, 30.0,
                     (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
            px += 60.0;
        }
        self.input_box(&self.full.timer_custom.clone(), "min", "timer_custom",
                       px, 142.0 + yo, 52.0, 30.0, a);
        let start_label = if self.full.timer_running { "Pause" }
                          else if left < self.full.timer_total && left > 0.0 { "Resume" }
                          else { "Start" };
        self.btn(start_label, x + w / 2.0 - 104.0, 188.0 + yo, 96.0, 36.0,
                 PAGE_COLORS[10], (0.09, 0.09, 0.09), a);
        self.btn("Reset", x + w / 2.0 + 8.0, 188.0 + yo, 96.0, 36.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.txt("Quick countdown, cat reminder when done.",
                 x + w / 2.0 + 116.0, 198.0 + yo, 190.0, 11.5, false, GREY, a);
    }

    fn draw_calendar(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let pad = 26.0;
        self.input_box(&self.full.cal_url.clone(),
                       "Google Calendar secret ICS URL…", "cal_url",
                       x + pad + slide, 52.0, w - pad * 2.0 - 188.0, 38.0, a);
        self.btn("Import", x + w - pad - 180.0, 52.0, 88.0, 38.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.btn("ICS file", x + w - pad - 88.0, 52.0, 88.0, 38.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.text_wrap(&self.full.cal_status.clone(), x + pad + slide, 98.0,
                       w - pad * 2.0, 11.5, false, color(GREY.0, GREY.1, GREY.2, a));
        let list_top = 134.0;
        let bottom = self.content_bottom();
        let events = self.upcoming_events();
        if events.is_empty() {
            self.txt("No events in the next 7 days.", x + pad + slide, list_top,
                     w - pad * 2.0, 13.5, true, (1.0, 1.0, 1.0), a);
            self.txt("Import your Google Calendar secret ICS address above.",
                     x + pad + slide, list_top + 22.0, w - pad * 2.0, 12.0, false, GREY, a);
            return;
        }
        let max_scroll = (events.len() as f32 * 42.0
            - (bottom - list_top)).max(0.0);
        self.full.page_scroll = self.full.page_scroll.clamp(0.0, max_scroll);
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(x + pad, list_top, w - pad * 2.0, bottom - list_top),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let mut cy = list_top - self.full.page_scroll;
        for (when, title) in events {
            if cy + 40.0 >= list_top && cy <= bottom {
                self.rrect(x + pad + slide, cy, w - pad * 2.0, 36.0, 12.0,
                           color(1.0, 1.0, 1.0, a * 0.055));
                self.txt(&when, x + pad + 12.0 + slide, cy + 10.0, 120.0, 12.0,
                         true, PAGE_COLORS[10], a);
                self.txt(&truncate(&title, 40), x + pad + 138.0 + slide, cy + 9.0,
                         w - pad * 2.0 - 150.0, 13.0, false, (1.0, 1.0, 1.0), a);
            }
            cy += 42.0;
        }
        unsafe { self.rt.PopAxisAlignedClip(); }
    }

    pub fn upcoming_events(&self) -> Vec<(String, String)> {
        let (year, month, day, hh, mm) = today_ymd();
        let today = days_from_civil(year, month, day);
        let now = today * 1440 + hh as i64 * 60 + mm as i64;
        let mut ev: Vec<(i64, String)> = self.full.cal_events.iter()
            .filter(|(t, _)| *t >= today * 1440 && *t < (today + 7) * 1440)
            .cloned().collect();
        ev.sort();
        ev.truncate(30);
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May",
            "June", "July", "August", "September", "October", "November", "December"];
        let _ = now;
        ev.into_iter().map(|(t, title)| {
            let d = t.div_euclid(1440);
            let mins = t.rem_euclid(1440);
            let when = if d == today {
                format!("Today {:02}:{:02}", mins / 60, mins % 60)
            } else {
                let (yy, m, dd) = civil_from_days(d);
                format!("{} {} {} {:02}:{:02}", dd, MONTHS[(m - 1) as usize], yy,
                        mins / 60, mins % 60)
            };
            (when, title)
        }).collect()
    }
}

pub fn parse_hhmm(s: &str) -> Option<i32> {
    let (h, m) = s.trim().get(..5)?.split_once(':')?;
    Some(h.parse::<i32>().ok()? * 60 + m.parse::<i32>().ok()?)
}
pub fn fmt_countdown(mins: i32) -> String {
    if mins < 60 {
        format!("in {mins} min")
    } else {
        format!("in {} h {} min", mins / 60, mins % 60)
    }
}
pub fn weather_label(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("☀", "Clear"),
        1 => ("☀", "Mostly clear"),
        2 => ("⛅", "Partly cloudy"),
        3 => ("☁", "Overcast"),
        45 | 48 => ("☁", "Foggy"),
        51 => ("🌧", "Light drizzle"),
        53 => ("🌧", "Drizzle"),
        55 => ("🌧", "Heavy drizzle"),
        61 => ("🌧", "Light rain"),
        63 => ("🌧", "Rain"),
        65 => ("🌧", "Heavy rain"),
        80 => ("🌧", "Light showers"),
        81 => ("🌧", "Showers"),
        82 => ("🌧", "Heavy showers"),
        95 => ("⛈", "Thunderstorm"),
        96 | 99 => ("⛈", "Thunderstorm with hail"),
        _ => ("⛅", "Partly cloudy"),
    }
}

impl State {
    /* Geometri Ask AI chat satu sumber draw+klik (680x364,
       tanpa header generik/dock): head 16..52, bar provider/
       model/Key/Clear r9, chat, tray lampiran, form, footer. */
    fn ai_geom(&self, x: f32, w: f32) -> [(f32, f32, f32, f32); 14] {
        let pad = 34.0;
        let form_y = self.h - 88.0;
        // 0 back,1 expand-head,2 translate-head,3 search-head,
        // 4 provider,5 model,6 key-btn,7 clear,8 attach,
        // 9 input,10 translate,11 search,12 expand,13 send
        let head_a = x + w - pad - 36.0 * 3.0 - 16.0; // pin di head_a-44
        let form_icons = x + w - pad - 36.0 * 4.0 - 24.0;
        [
            (x + pad, 16.0, 36.0, 36.0),
            (head_a, 16.0, 36.0, 36.0),
            (head_a + 44.0, 16.0, 36.0, 36.0),
            (head_a + 88.0, 16.0, 36.0, 36.0),
            (x + pad, 70.0, 110.0, 30.0),
            (x + pad + 116.0, 70.0, 196.0, 30.0),
            (x + pad + 318.0, 70.0, 62.0, 30.0),
            (x + pad + 386.0, 70.0, 72.0, 30.0),
            (x + pad, form_y, 36.0, 36.0),
            (x + pad + 44.0, form_y - 2.0, form_icons - (x + pad + 44.0) - 8.0, 40.0),
            (form_icons, form_y, 36.0, 36.0),
            (form_icons + 44.0, form_y, 36.0, 36.0),
            (form_icons + 88.0, form_y, 36.0, 36.0),
            (form_icons + 132.0, form_y, 36.0, 36.0),
        ]
    }
    fn ai_icon_btn(&self, label: &str, r: (f32, f32, f32, f32), a: f32) {
        self.pressable(r.0, r.1, r.2, r.3, r.2 / 2.0, (0.75, 0.35, 0.95));
        self.circle(r.0 + r.2 / 2.0, r.1 + r.3 / 2.0, r.2 / 2.0,
                    color(0.17, 0.17, 0.18, a), true);
        self.txt_c(label, r.0, r.1 + r.3 / 2.0 - 9.0, r.2, 13.0, true,
                   (1.0, 1.0, 1.0), a);
    }
    fn ai_expand_icon(&self, r: (f32, f32, f32, f32), a: f32) {
        self.pressable(r.0, r.1, r.2, r.3, r.2 / 2.0, (0.75, 0.35, 0.95));
        self.circle(r.0 + 18.0, r.1 + 18.0, 18.0,
                    color(0.17, 0.17, 0.18, a), true);
        let c = color(1.0, 1.0, 1.0, a);
        for (sx, sy) in [(1.0f32, -1.0f32), (-1.0, 1.0)] {
            let (px2, py2) = (r.0 + 18.0 + sx * 6.0, r.1 + 18.0 + sy * 6.0);
            self.line(px2 - sx * 5.0, py2, px2, py2, 2.0, c);
            self.line(px2, py2, px2, py2 - sy * 5.0, 2.0, c);
            self.line(r.0 + 18.0 + sx * 1.5, r.1 + 18.0 + sy * 1.5, px2, py2, 2.0, c);
        }
    }
    fn ai_search_icon(&self, r: (f32, f32, f32, f32), a: f32) {
        self.pressable(r.0, r.1, r.2, r.3, r.2 / 2.0, (0.75, 0.35, 0.95));
        self.circle(r.0 + 18.0, r.1 + 18.0, 18.0,
                    color(0.17, 0.17, 0.18, a), true);
        let c = color(1.0, 1.0, 1.0, a);
        self.circle(r.0 + 16.0, r.1 + 16.0, 6.0, c, false);
        self.line(r.0 + 20.5, r.1 + 20.5, r.0 + 25.0, r.1 + 25.0, 2.2, c);
    }
    fn draw_ai(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        if !self.full.ai_chat {
            // Pill mode 720x78: back + kucing + attach + input +
            // translate/search/expand + kirim.
            let bc = color(0.78, 0.78, 0.80, a);
            self.pressable(x + 14.0 + slide, 21.0, 36.0, 36.0, 18.0,
                           (0.75, 0.35, 0.95));
            self.pressable(x + 94.0 + slide, 21.0, 30.0, 36.0, 15.0,
                           (0.75, 0.35, 0.95));
            self.pressable(x + w - 61.0, 20.0, 38.0, 38.0, 19.0,
                           (0.36, 0.36, 0.84));
            self.line(x + 35.0 + slide, 31.0, x + 27.0 + slide, 39.0, 2.4, bc);
            self.line(x + 27.0 + slide, 39.0, x + 35.0 + slide, 47.0, 2.4, bc);
            self.cat(x + 74.0 + slide, 39.0, 1.0, a);
            self.txt_c("📎", x + 94.0 + slide, 30.0, 30.0, 15.0, false,
                       (0.78, 0.78, 0.80), a);
            self.input_box(&self.full.ai_input.clone(), "Ask AI anything…", "ai",
                           x + 130.0 + slide, 19.0, w - 330.0, 40.0, a);
            self.ai_icon_btn("文A", (x + w - 196.0, 21.0, 36.0, 36.0), a);
            self.ai_search_icon((x + w - 152.0, 21.0, 36.0, 36.0), a);
            self.ai_expand_icon((x + w - 108.0, 21.0, 36.0, 36.0), a);
            let send_a = if self.full.ai_busy { a * 0.45 } else { a };
            self.circle(x + w - 42.0, 39.0, 19.0,
                        color(0.36, 0.36, 0.84, send_a), true);
            self.txt_c("↑", x + w - 61.0, 28.0, 38.0, 17.0, true,
                       (1.0, 1.0, 1.0), send_a);
            // Badge jumlah lampiran di tombol attach pill.
            if !self.full.ai_attach.is_empty() {
                let has_err = self.full.ai_attach.iter()
                    .any(|att| self.attachment_error(att).is_some());
                let bg = if has_err { (1.0, 0.27, 0.23) }
                         else { (0.75, 0.35, 0.95) };
                self.circle(x + 122.0 + slide, 23.0, 9.0,
                            color(bg.0, bg.1, bg.2, a), true);
                self.txt_c(&self.full.ai_attach.len().to_string(),
                           x + 113.0 + slide, 17.0, 18.0, 10.5, true,
                           (1.0, 1.0, 1.0), a);
            }
            if self.full.drop_route == 2 {
                self.rrect(x + 14.0 + slide, 8.0, w - 28.0, 62.0, 20.0,
                           color(0.75, 0.35, 0.95, a * 0.16));
                self.rrect_stroke(x + 14.0 + slide, 8.0, w - 28.0, 62.0,
                                  20.0, color(0.75, 0.35, 0.95, a), 1.6);
                let label = if self.full.drop_count > 0 {
                    format!("Drop {} file{} to attach", self.full.drop_count,
                            if self.full.drop_count == 1 { "" } else { "s" })
                } else {
                    "Drop files to attach".to_string()
                };
                self.txt_c(&label, x + slide, 31.0, w, 14.0, true,
                           (1.0, 1.0, 1.0), a);
            }
            return;
        }
        // Chat chrome preview.
        let g = self.ai_geom(x + slide, w);
        let pad = 34.0;
        // Header khusus: back + kucing + Ask AI anything + aksi.
        self.pressable(g[0].0, g[0].1, g[0].2, g[0].3, 18.0,
                       (0.75, 0.35, 0.95));
        self.circle(g[0].0 + 18.0, g[0].1 + 18.0, 18.0,
                    color(0.17, 0.17, 0.18, a), true);
        let bc = color(1.0, 1.0, 1.0, a);
        self.line(g[0].0 + 22.0, g[0].1 + 11.0, g[0].0 + 15.0, g[0].1 + 18.0, 2.4, bc);
        self.line(g[0].0 + 15.0, g[0].1 + 18.0, g[0].0 + 22.0, g[0].1 + 25.0, 2.4, bc);
        self.cat(x + pad + 62.0 + slide, 34.0, 1.05, a);
        self.txt("Ask AI anything", x + pad + 88.0 + slide, 24.0, 200.0,
                 16.0, false, GREY, a);
        // Tombol pin Ask AI (mockup v2): emas saat pinned.
        let pin_r = (g[1].0 - 44.0, 16.0, 36.0, 36.0);
        self.pressable(pin_r.0, pin_r.1, pin_r.2, pin_r.3, 18.0,
                       (1.0, 0.76, 0.20));
        self.circle(pin_r.0 + 18.0, pin_r.1 + 18.0, 18.0,
                    color(0.17, 0.17, 0.18, a), true);
        let pc = if self.pinned { color(1.0, 0.76, 0.20, a) }
                 else { color(0.78, 0.78, 0.80, a) };
        self.circle(pin_r.0 + 18.0, pin_r.1 + 13.0, 5.0, pc, true);
        self.line(pin_r.0 + 13.0, pin_r.1 + 17.0, pin_r.0 + 23.0, pin_r.1 + 17.0, 2.4, pc);
        self.line(pin_r.0 + 18.0, pin_r.1 + 17.0, pin_r.0 + 18.0, pin_r.1 + 27.0, 2.4, pc);
        self.ai_expand_icon(g[1], a);
        self.ai_icon_btn("文A", g[2], a);
        self.ai_search_icon(g[3], a);
        self.line(x + pad + slide, 62.0, x + w - pad + slide, 62.0, 1.0,
                  color(1.0, 1.0, 1.0, a * 0.10));
        // Bar provider/model/Key/Clear r9.
        for (i, label) in [(4usize, PROVIDERS[self.full.ai_provider]),
                           (6, "Key"), (7, "Clear")] {
            let r = g[i];
            self.rrect(r.0, r.1, r.2, r.3, 9.0, color(0.12, 0.12, 0.13, a));
            self.rrect_stroke(r.0, r.1, r.2, r.3, 9.0,
                              color(1.0, 1.0, 1.0, a * 0.12), 1.0);
            self.txt_c(label, r.0, r.1 + 7.0, r.2, 12.5, false,
                       (1.0, 1.0, 1.0), a);
        }
        self.input_box_r(&self.full.ai_model.clone(), "Model", "ai_model",
                         g[5].0, g[5].1, g[5].2, g[5].3, 9.0, a);
        let list_top = 110.0;
        // Pesan; empty = kosong (preview).
        let tray_h = if self.full.ai_attach.is_empty() { 0.0 } else { 44.0 };
        let list_bottom = self.h - 96.0 - tray_h;
        if !self.full.ai_msgs.is_empty() || self.full.ai_busy {
            unsafe {
                self.rt.PushAxisAlignedClip(
                    &rect(x + pad, list_top, w - pad * 2.0,
                          (list_bottom - list_top).max(10.0)),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            let msg_h = |this: &Self, is_user: bool, msg: &str| -> f32 {
                if is_user {
                    let bw = (this.measure_text(msg, 14.5, false) + 30.0)
                        .min((w - pad * 2.0) * 0.82);
                    this.wrap_height(msg, bw - 30.0, 14.5, false) + 18.0
                } else {
                    this.wrap_height(msg, (w - pad * 2.0) * 0.96, 15.0, false) + 14.0
                }
            };
            let mut total = 0.0f32;
            for (u, m) in &self.full.ai_msgs {
                total += msg_h(self, *u, m) + 4.0;
            }
            if self.full.ai_busy {
                total += 34.0;
            }
            let max_scroll = (total - (list_bottom - list_top)).max(0.0);
            self.full.page_scroll = self.full.page_scroll.clamp(0.0, max_scroll);
            let mut cy = list_top - self.full.page_scroll;
            for (is_user, msg) in self.full.ai_msgs.clone() {
                let mh = msg_h(self, is_user, &msg);
                if cy + mh >= list_top && cy <= list_bottom {
                    if is_user {
                        let bw = (self.measure_text(&msg, 14.5, false) + 30.0)
                            .min((w - pad * 2.0) * 0.82);
                        self.rrect(x + w - pad - bw + slide, cy, bw, mh - 4.0,
                                   16.0, color(0.17, 0.17, 0.18, a)); // #2c2c2e
                        self.text_wrap(&msg, x + w - pad - bw + 15.0 + slide,
                                       cy + 9.0, bw - 30.0, 14.5, false,
                                       color(1.0, 1.0, 1.0, a));
                    } else {
                        let is_err = msg.starts_with("Could not")
                            || msg.starts_with("Add an API key")
                            || msg.starts_with("Translation failed")
                            || msg.contains("API key above");
                        if is_err {
                            let bw = (self.measure_text(&msg, 15.0, false) + 30.0)
                                .min((w - pad * 2.0) * 0.96);
                            self.rrect(x + pad + slide, cy, bw, mh - 4.0, 16.0,
                                       color(1.0, 0.27, 0.23, a * 0.16));
                            self.text_wrap(&msg, x + pad + 15.0 + slide, cy + 7.0,
                                           bw - 30.0, 15.0, false,
                                           color(1.0, 0.62, 0.59, a));
                        } else {
                            self.text_wrap(&msg, x + pad + 2.0 + slide, cy + 2.0,
                                           (w - pad * 2.0) * 0.96, 15.0, false,
                                           color(0.96, 0.96, 0.97, a));
                        }
                    }
                }
                cy += mh + 4.0;
            }
            if self.full.ai_busy {
                self.txt("…", x + pad + 2.0 + slide, cy + 2.0, 60.0, 18.0,
                         true, GREY, a);
            }
            unsafe { self.rt.PopAxisAlignedClip(); }
        }
        // Attachment tray multi-chip: scroll horizontal,
        // thumbnail gambar / badge format, error merah per chip.
        if !self.full.ai_attach.is_empty() {
            let ty = self.h - 132.0;
            let rects = self.ai_tray_rects(x + slide, w);
            let atts = self.full.ai_attach.clone();
            unsafe {
                self.rt.PushAxisAlignedClip(
                    &rect(x + pad + slide, ty - 2.0, w - pad * 2.0, 42.0),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            for (att, (_, r, close)) in atts.iter().zip(rects.iter()) {
                let err = self.attachment_error(att);
                self.rrect(r.0, r.1, r.2, r.3, 10.0,
                           color(0.15, 0.15, 0.17, a));
                if err.is_some() {
                    self.rrect_stroke(r.0, r.1, r.2, r.3, 10.0,
                                      color(1.0, 0.27, 0.23, a), 1.4);
                }
                // Thumbnail / badge format 30x30.
                self.rrect(r.0 + 4.0, r.1 + 4.0, 30.0, 30.0, 7.0,
                           color(0.20, 0.20, 0.22, a));
                if !self.draw_attachment_thumb(att, r.0 + 4.0, r.1 + 4.0,
                                               30.0, 30.0, a) {
                    self.txt_c(att.kind.label(), r.0 + 4.0, r.1 + 13.0,
                               30.0, 8.5, true, (1.0, 1.0, 1.0), a);
                }
                if err.is_some() {
                    self.circle(r.0 + 34.0, r.1 + 4.0, 7.0,
                                color(1.0, 0.27, 0.23, a), true);
                    self.txt_c("!", r.0 + 27.0, r.1 - 1.0, 14.0, 10.0,
                               true, (1.0, 1.0, 1.0), a);
                }
                self.txt(&self.ellipsize(&att.name, 11.5, false, 78.0),
                         r.0 + 40.0, r.1 + 5.0, 78.0, 11.5, false,
                         (0.93, 0.93, 0.95), a);
                let second = match &err {
                    Some(e) => self.ellipsize(e, 9.5, false, 78.0),
                    None => crate::attachments::format_size(att.size),
                };
                self.txt(&second, r.0 + 40.0, r.1 + 21.0, 78.0, 9.5,
                         false,
                         if err.is_some() { (1.0, 0.55, 0.52) } else { GREY },
                         a);
                self.pressable(close.0, close.1, close.2, close.3, 14.0,
                               (1.0, 0.27, 0.23));
                self.circle(close.0 + 14.0, close.1 + 14.0, 10.0,
                            color(0.23, 0.23, 0.24, a), true);
                self.txt_c("×", close.0 + 4.0, close.1 + 7.0, 20.0, 12.0,
                           false, (1.0, 1.0, 1.0), a);
            }
            unsafe { self.rt.PopAxisAlignedClip(); }
            // Scrollbar tipis + hitungan bila tray overflow.
            let content_w = atts.len() as f32 * 156.0 - 8.0;
            let view_w = w - pad * 2.0;
            if content_w > view_w {
                let track_w = view_w - 44.0;
                let thumb_w = (track_w * view_w / content_w).max(36.0);
                let max_scroll = content_w - view_w;
                let frac = self.full.ai_attach_scroll.clamp(0.0, max_scroll)
                    / max_scroll;
                self.rrect(x + pad + slide, ty + 40.0, track_w, 3.0, 1.5,
                           color(1.0, 1.0, 1.0, a * 0.12));
                self.rrect(x + pad + slide + (track_w - thumb_w) * frac,
                           ty + 40.0, thumb_w, 3.0, 1.5,
                           color(0.75, 0.35, 0.95, a * 0.85));
                self.txt_r(&format!("{}/{}", atts.len(),
                                    crate::attachments::MAX_ATTACHMENTS),
                           x + w - pad - 40.0 + slide, ty + 38.0, 40.0,
                           10.0, false, GREY, a);
            }
        }
        // Form: attach + input pill + translate/search/expand + send.
        self.ai_icon_btn("📎", g[8], a);
        self.input_box_r(&self.full.ai_input.clone(), "Ask AI anything…", "ai",
                         g[9].0, g[9].1, g[9].2, g[9].3, 20.0, a);
        self.ai_icon_btn("文A", g[10], a);
        self.ai_search_icon(g[11], a);
        self.ai_expand_icon(g[12], a);
        let send_a = if self.full.ai_busy { a * 0.45 } else { a };
        self.pressable(g[13].0, g[13].1, g[13].2, g[13].3, 18.0,
                       (0.36, 0.36, 0.84));
        self.circle(g[13].0 + 18.0, g[13].1 + 18.0, 18.0,
                    color(0.36, 0.36, 0.84, send_a), true);
        self.txt_c("↑", g[13].0, g[13].1 + 8.0, 36.0, 16.0, true,
                   (1.0, 1.0, 1.0), send_a);
        // Footer: provider label + Copy/New chat pill.
        let foot_y = self.h - 40.0;
        self.txt(&format!("{} · Enter to ask a follow-up{}",
                          PROVIDERS[self.full.ai_provider],
                          if self.full.ai_attach.is_empty() { "" }
                          else { " · max 10 files, 20 MB" }),
                 x + pad + slide, foot_y + 6.0, 300.0, 12.5, false, GREY, a);
        let copied = now_tick() < self.full.ai_copied_until;
        self.btn(if copied { "Copied" } else { "Copy" },
                 x + w - pad - 176.0 + slide, foot_y, 72.0, 30.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.btn("New chat", x + w - pad - 96.0 + slide, foot_y, 96.0, 30.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        // Overlay drag-in Ask AI: zona composer/tray menyala.
        if self.full.drop_route == 2 {
            let oy = self.h - 140.0;
            self.rrect(x + 22.0 + slide, oy, w - 44.0, 96.0, 18.0,
                       color(0.75, 0.35, 0.95, a * 0.14));
            self.rrect_stroke(x + 22.0 + slide, oy, w - 44.0, 96.0, 18.0,
                              color(0.75, 0.35, 0.95, a), 1.6);
            let label = if self.full.drop_count > 0 {
                format!("Drop {} file{} to attach", self.full.drop_count,
                        if self.full.drop_count == 1 { "" } else { "s" })
            } else {
                "Drop files to attach".to_string()
            };
            self.txt_c(&label, x + slide, oy + 14.0, w, 14.0, true,
                       (1.0, 1.0, 1.0), a);
        }
        // Chooser sheet mockup v2: provider segmented, model
        // list, API key + Save. Overlay di bawah header.
        if self.full.ai_key_open {
            let sx = x + pad + slide;
            let sw = w - pad * 2.0;
            self.rrect(x + 14.0 + slide, 56.0, w - 28.0, self.h - 68.0, 18.0,
                       color(0.055, 0.055, 0.06, a));
            self.rrect_stroke(x + 14.0 + slide, 56.0, w - 28.0, self.h - 68.0,
                              18.0, color(1.0, 1.0, 1.0, a * 0.10), 1.0);
            self.pressable(x + w - pad - 28.0 + slide, 58.0, 28.0, 28.0,
                           14.0, (1.0, 0.27, 0.23));
            self.txt_c("×", x + w - pad - 24.0 + slide, 62.0, 24.0, 16.0,
                       false, (0.78, 0.78, 0.80), a);
            self.txt("Provider", sx, 68.0, 120.0, 12.5, false, GREY, a);
            let pw = (sw - 24.0) / 4.0;
            for (i, name) in PROVIDERS.iter().enumerate() {
                let px = sx + i as f32 * (pw + 8.0);
                let sel = i == self.full.ai_provider;
                self.rrect(px, 86.0, pw, 34.0, 12.0, color(0.14, 0.14, 0.15, a));
                if sel {
                    self.rrect_stroke(px, 86.0, pw, 34.0, 12.0,
                                      color(1.0, 0.76, 0.20, a), 1.8);
                }
                self.txt_c(name, px, 95.0, pw, 13.5, sel,
                           (1.0, 1.0, 1.0), a);
            }
            self.txt("Model", sx, 130.0, 80.0, 12.5, false, GREY, a);
            // Model custom tetap bisa diketik di kanan label.
            self.input_box_r(&self.full.ai_model.clone(), "Custom model",
                             "ai_model", sx + sw - 240.0, 124.0, 240.0, 26.0, 9.0, a);
            for (i, m) in MODELS[self.full.ai_provider].iter().enumerate() {
                let my = 156.0 + i as f32 * 36.0;
                let sel = self.full.ai_model == *m;
                self.rrect(sx, my, sw, 30.0, 11.0,
                           if sel { color(0.17, 0.17, 0.18, a) }
                           else { color(0.12, 0.12, 0.13, a) });
                self.txt(m, sx + 14.0, my + 8.0, sw - 60.0, 13.5, sel,
                         (1.0, 1.0, 1.0), a);
                if sel {
                    self.txt_c("✓", sx + sw - 36.0, my + 7.0, 24.0, 15.0,
                               true, (1.0, 0.76, 0.20), a);
                }
            }
            self.txt("API key", sx, 268.0, 120.0, 12.5, false, GREY, a);
            let key_shown = if self.full.focus == "ai_key" {
                self.full.ai_key.clone()
            } else if self.full.ai_key.is_empty() {
                String::new()
            } else {
                "••••••••".into()
            };
            self.input_box_r(&key_shown, "Paste your API key", "ai_key",
                             sx, 286.0, sw - 104.0, 36.0, 11.0, a);
            self.btn("Save", sx + sw - 92.0, 286.0, 92.0, 36.0,
                     (1.0, 0.76, 0.20), (0.05, 0.05, 0.05), a);
            self.txt("Stored only on this PC. Also editable in Settings > Ask AI.",
                     sx, 330.0, sw, 11.5, false, GREY, a);
        }
    }

    fn draw_clip(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let pad = 26.0;
        let search_w = if self.page_full { 240.0 } else { 150.0 };
        self.input_box(&self.full.clip_search.clone(), "Search clipboard history…",
                       "clip_search", x + pad + slide, 52.0, search_w, 38.0, a);
        let mut bx = x + pad + search_w + 8.0 + slide;
        for (label, bw) in [("Add current", 96.0), ("Paste test", 88.0), ("Clear", 72.0)] {
            self.btn(label, bx, 52.0, bw, 38.0, (0.17, 0.17, 0.18),
                     (1.0, 1.0, 1.0), a);
            bx += bw + 8.0;
        }
        let capture_off = !self.full.on("clipboardCapture");
        if capture_off {
            // Wrap 2 baris utuh (sebelumnya kepotong tepi kanan).
            self.text_wrap(
                "Clipboard capture is off by default. Enable it in Settings → Tools, or tap Add current.",
                x + pad + slide, 98.0, w - pad * 2.0, 11.5, false,
                color(GREY.0, GREY.1, GREY.2, a));
        }
        let list_top = if capture_off { 134.0 } else { 122.0 };
        let bottom = self.content_bottom();
        let q = self.full.clip_search.to_lowercase();
        let items: Vec<(usize, bool, String)> = self.full.clip.iter().enumerate()
            .filter(|(_, (_, t))| q.is_empty() || t.to_lowercase().contains(&q))
            .map(|(i, (p, t))| (i, *p, t.clone())).collect();
        if items.is_empty() {
            self.txt_c("Nothing copied yet. Copy text anywhere and it will appear here.", x + slide, list_top + 30.0, w, 13.0,
                       true, (1.0, 1.0, 1.0), a);
            return;
        }
        let max_scroll = (items.len() as f32 * 46.0
            - (bottom - list_top)).max(0.0);
        self.full.page_scroll = self.full.page_scroll.clamp(0.0, max_scroll);
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(x + pad, list_top, w - pad * 2.0, bottom - list_top),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let mut cy = list_top - self.full.page_scroll;
        for (_, pinned, text) in items {
            if cy + 44.0 >= list_top && cy <= bottom {
                self.rrect(x + pad + slide, cy, w - pad * 2.0, 40.0, 13.0,
                           color(1.0, 1.0, 1.0, a * 0.055));
                self.txt(&truncate(&text.replace('\n', " "), 56),
                         x + pad + 14.0 + slide, cy + 11.0, w - pad * 2.0 - 96.0,
                         13.5, false, (1.0, 1.0, 1.0), a);
                // Pin + hapus
                self.pressable(x + w - pad - 66.0, cy + 6.0, 28.0, 28.0,
                               14.0, PAGE_COLORS[12]);
                self.pressable(x + w - pad - 34.0, cy + 6.0, 28.0, 28.0,
                               14.0, (1.0, 0.27, 0.23));
                let pc = if pinned { PAGE_COLORS[12] } else { GREY };
                self.circle(x + w - pad - 52.0, cy + 20.0, 11.0,
                            color(pc.0, pc.1, pc.2, a * if pinned { 1.0 } else { 0.35 }),
                            pinned);
                self.txt_c("×", x + w - pad - 34.0, cy + 9.0, 26.0, 16.0, false,
                           (0.7, 0.7, 0.72), a);
            }
            cy += 46.0;
        }
        unsafe { self.rt.PopAxisAlignedClip(); }
    }

    fn draw_ocr(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let pad = 26.0;
        let drop_h = if self.page_full { 120.0 } else { 96.0 };
        self.rrect(x + pad + slide, 52.0, w - pad * 2.0, drop_h, 16.0,
                   color(1.0, 1.0, 1.0, a * 0.04));
        self.dock_icon(9, x + w / 2.0 + slide, 52.0 + drop_h / 2.0 - 14.0,
                       page_color(9, a));
        self.txt_c("Drop or paste a screenshot",
                   x + slide, 52.0 + drop_h / 2.0 + 2.0, w, 13.5, true,
                   (1.0, 1.0, 1.0), a);
        // Status wrap rata tengah utuh (sebelumnya truncate +
        // kepotong tepi kanan).
        self.text_wrap_c(&self.full.ocr_status.clone(),
                         x + pad + 16.0 + slide, 52.0 + drop_h / 2.0 + 20.0,
                         w - pad * 2.0 - 32.0, 11.5, false,
                         color(GREY.0, GREY.1, GREY.2, a));
        let out_y = 52.0 + drop_h + 12.0;
        let out_h = (self.content_bottom() - out_y - 44.0).max(40.0);
        self.rrect(x + pad + slide, out_y, w - pad * 2.0, out_h, 13.0,
                   color(0.11, 0.11, 0.12, a));
        if self.full.ocr_text.is_empty() {
            self.txt("Extracted text will appear here. You can edit it before copying…",
                     x + pad + 12.0 + slide, out_y + 10.0, w - pad * 2.0 - 24.0,
                     13.0, false, GREY, a);
        } else {
            let shown = self.full.ocr_text.clone();
            self.text_wrap(&shown, x + pad + 12.0 + slide, out_y + 10.0,
                           w - pad * 2.0 - 24.0, 13.5, false, color(1.0, 1.0, 1.0, a));
        }
        let by = self.content_bottom() - 38.0;
        self.btn("Extract text", x + pad + slide, by, 110.0, 34.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.btn("Copy text", x + pad + 118.0 + slide, by, 104.0, 34.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.btn("Clear", x + pad + 230.0 + slide, by, 84.0, 34.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
    }

    fn draw_notes(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let pad = 26.0;
        let side_w = if self.page_full { 188.0 } else { 148.0 };
        // Daftar catatan
        self.btn("+ Note", x + pad + slide, 52.0, 92.0, 34.0,
                 (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        let list_top = 94.0;
        let bottom = self.content_bottom();
        // Clamp scroll: tanpa ini scroll ke atas bikin daftar
        // notes hilang ke atas clip (page_scroll tak terbatas).
        let max_scroll = (self.full.notes.len() as f32 * 42.0
            - (bottom - list_top)).max(0.0);
        self.full.page_scroll = self.full.page_scroll.clamp(0.0, max_scroll);
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(x + pad, list_top, side_w, bottom - list_top),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let mut cy = list_top - self.full.page_scroll;
        for (i, note) in self.full.notes.clone().iter().enumerate() {
            if cy + 40.0 >= list_top && cy <= bottom {
                let active = i == self.full.note_idx;
                self.rrect(x + pad + slide, cy, side_w, 36.0, 12.0,
                           color(1.0, 0.84, 0.04, a * if active { 0.20 } else { 0.055 }));
                let title = note.lines().next().filter(|l| !l.trim().is_empty())
                    .unwrap_or("Empty note");
                self.txt(&truncate(title, 20), x + pad + 12.0 + slide, cy + 9.0,
                         side_w - 24.0, 13.0, active, (1.0, 1.0, 1.0), a);
            }
            cy += 42.0;
        }
        unsafe { self.rt.PopAxisAlignedClip(); }
        // Editor
        let ex = x + pad + side_w + 12.0 + slide;
        let ew = w - pad * 2.0 - side_w - 12.0;
        let eh = bottom - 52.0 - 44.0;
        self.rrect(ex, 52.0, ew, eh, 14.0, color(0.11, 0.11, 0.12, a));
        let note = self.full.notes.get(self.full.note_idx).cloned().unwrap_or_default();
        // Satu layout untuk teks + highlight + caret: posisi caret
        // nempel teks persis, termasuk baris wrap & rata tengah.
        let layout = self.note_layout(&note, ew);
        let (sel_lo, sel_hi) = self.note_sel_range();
        if sel_hi > sel_lo {
            if let Some(layout) = &layout {
                unsafe {
                    let mut rects = [DWRITE_HIT_TEST_METRICS::default(); 64];
                    let mut count = 0u32;
                    let start16 = Self::note_utf16(&note, sel_lo);
                    let len16 = Self::note_utf16(&note, sel_hi) - start16;
                    if layout.HitTestTextRange(start16, len16, ex + 14.0, 64.0,
                                               Some(&mut rects[..]),
                                               &mut count).is_ok() {
                        for r in &rects[..(count as usize).min(64)] {
                            self.rrect(r.left - 1.0, r.top,
                                       r.width + 2.0, r.height, 3.0,
                                       color(0.25, 0.45, 0.95, a * 0.55));
                        }
                    }
                }
            }
        }
        if note.is_empty() {
            self.text_wrap_c("Write a quick note… saved automatically on this PC.",
                             ex + 14.0, 64.0, ew - 28.0, 13.5, false,
                             color(GREY.0, GREY.1, GREY.2, a));
        } else if let Some(layout) = &layout {
            unsafe {
                self.rt.DrawTextLayout(
                    Vector2 { X: ex + 14.0, Y: 64.0 }, layout,
                    &self.brush(color(1.0, 1.0, 1.0, a)),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
        }
        // Pause animasi kedip saat block teks: caret solid.
        if self.full.focus == "note"
            && ((now_tick() / 530) % 2 == 0 || self.drag == Drag::NoteSelect) {
            let caret = self.note_clamp(self.full.note_caret);
            let mut cx = ex + ew / 2.0;
            let mut cyy = 64.0;
            let mut ch = 18.0;
            if let Some(layout) = &layout {
                unsafe {
                    let (mut px, mut py) = (0.0f32, 0.0f32);
                    let mut m = DWRITE_HIT_TEST_METRICS::default();
                    if layout.HitTestTextPosition(
                        Self::note_utf16(&note, caret), false,
                        &mut px, &mut py, &mut m).is_ok() {
                        cx = ex + 14.0 + px;
                        cyy = 64.0 + py;
                        ch = m.height.max(14.0);
                    }
                }
            }
            self.line(cx, cyy, cx, cyy + ch, 1.6, color(1.0, 1.0, 1.0, a));
        }
        let by = bottom - 38.0;
        // Tombol rata kanan tepi editor (normal ew=282: cluster
        // 206px + "Saved locally" 70px pas; sebelumnya Delete
        // keluar panel 44px).
        self.txt("Saved locally", ex, by + 10.0, 70.0, 11.5, false, GREY, a);
        self.btn("Copy", ex + ew - 206.0, by, 62.0, 34.0, (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.btn("Clear", ex + ew - 138.0, by, 62.0, 34.0, (0.17, 0.17, 0.18), (1.0, 1.0, 1.0), a);
        self.btn("Delete", ex + ew - 70.0, by, 70.0, 34.0,
                 (0.17, 0.17, 0.18), (1.0, 0.45, 0.42), a);
    }

    /* ---------- Translate 100+ bahasa + reading ---------- */
    fn tr_lang(&self, code: &str) -> &'static crate::translate::Language {
        crate::translate::language(code)
            .unwrap_or(&crate::translate::AUTO_LANGUAGE)
    }
    fn tr_has_script_row(&self) -> bool {
        self.full.tr_to == "ja"
            || self.full.tr_to == "zh-CN"
            || self.full.tr_to == "zh-TW"
    }
    /* Geometri Translate satu sumber draw+klik.
       (pad, lang_y, lang_h, src_w, swap_w, box_y, box_h,
        script_y, actions_y, actions_h, out_y, out_h)
       Normal 494x330 bertumpuk; expand 680x364 dua kolom.
       Dock tetap di bawah content_bottom. */
    fn tr_geom(&self, w: f32)
        -> (f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32) {
        let script = self.tr_has_script_row();
        if self.page_full {
            let pad = 26.0;
            let half = (w - pad * 2.0 - 52.0) / 2.0;
            if script {
                (pad, 48.0, 52.0, half, 52.0, 106.0, 108.0,
                 220.0, 252.0, 32.0, 106.0, 108.0)
            } else {
                (pad, 48.0, 52.0, half, 52.0, 106.0, 112.0,
                 224.0, 252.0, 32.0, 106.0, 112.0)
            }
        } else {
            let pad = 20.0;
            if script {
                (pad, 48.0, 52.0, 195.0, 44.0, 106.0, 38.0,
                 148.0, 180.0, 28.0, 212.0, 48.0)
            } else {
                (pad, 48.0, 52.0, 195.0, 44.0, 106.0, 48.0,
                 158.0, 160.0, 30.0, 196.0, 64.0)
            }
        }
    }
    fn tr_display_out(&self) -> String {
        if self.full.tr_to == "ja" {
            match self.full.value("trJapaneseScript").as_str() {
                "kana" if !self.full.tr_kana.is_empty() =>
                    return self.full.tr_kana.clone(),
                "romaji" if !self.full.tr_out_reading.is_empty() =>
                    return self.full.tr_out_reading.clone(),
                _ => {}
            }
        }
        if self.full.tr_to == "zh-CN" && !self.full.tr_simplified.is_empty() {
            return self.full.tr_simplified.clone();
        }
        if self.full.tr_to == "zh-TW" && !self.full.tr_traditional.is_empty() {
            return self.full.tr_traditional.clone();
        }
        self.full.tr_out.clone()
    }
    fn tr_reading_visible(&self) -> bool {
        self.full.on("trReading")
            && self.tr_lang(&self.full.tr_to).non_latin
            && !(self.full.tr_to == "ja"
                && self.full.value("trJapaneseScript") == "romaji")
            && (!self.full.tr_out_reading.is_empty()
                || !self.full.tr_status.is_empty())
    }
    fn tr_copy(&mut self, mode: u8) {
        let shown = self.tr_display_out();
        let reading = if self.full.tr_out_reading.is_empty() {
            None
        } else {
            Some(self.full.tr_out_reading.as_str())
        };
        match crate::translate::copy_text(mode, &shown, reading) {
            Some(t) => {
                clip_set(&t);
                self.toast("Copied", match mode {
                    1 => "Reading copied.",
                    2 => "Translation and reading copied.",
                    _ => "Translation copied.",
                });
            }
            None => self.toast("Nothing to copy",
                if mode == 0 { "Translate something first." }
                else { "No reading available for this result." }),
        }
    }
    fn tr_clear(&mut self) {
        self.full.tr_in.clear();
        self.full.tr_out.clear();
        self.full.tr_in_reading.clear();
        self.full.tr_out_reading.clear();
        self.full.tr_kana.clear();
        self.full.tr_simplified.clear();
        self.full.tr_traditional.clear();
        self.full.tr_detected.clear();
        self.full.tr_status.clear();
        self.full.tr_reading_stale = false;
        self.full.tr_in_scroll = 0.0;
        self.full.tr_out_scroll = 0.0;
        self.focus_field("tr_in");
    }
    fn tr_swap(&mut self) {
        let detected = if self.full.tr_detected.is_empty() {
            None
        } else {
            Some(self.full.tr_detected.as_str())
        };
        match crate::translate::swap_codes(
            &self.full.tr_from, &self.full.tr_to, detected) {
            Some((from, to)) => {
                self.full.tr_from = from;
                self.full.tr_to = to;
                std::mem::swap(&mut self.full.tr_in, &mut self.full.tr_out);
                std::mem::swap(&mut self.full.tr_in_reading,
                               &mut self.full.tr_out_reading);
                self.full.tr_kana.clear();
                self.full.tr_simplified.clear();
                self.full.tr_traditional.clear();
                self.full.tr_detected.clear();
                self.full.tr_status.clear();
                self.full.tr_reading_stale = false;
                self.full.tr_in_scroll = 0.0;
                self.full.tr_out_scroll = 0.0;
                crate::translate::push_recent(
                    &mut self.full.tr_recent, &self.full.tr_from.clone());
                crate::translate::push_recent(
                    &mut self.full.tr_recent, &self.full.tr_to.clone());
                self.full.save();
            }
            None => self.toast("Auto detect",
                "Translate once first, or choose a source language to swap."),
        }
        self.full.needs_draw = true;
    }
    fn tr_open_picker(&mut self, side: u8) {
        self.full.tr_picker = side;
        self.full.tr_search.clear();
        self.full.tr_search_caret = 0;
        self.full.tr_search_anchor = 0;
        self.full.tr_picker_scroll = 0.0;
        self.full.tr_picker_pending.clear();
        let cur = if side == 1 { &self.full.tr_from } else { &self.full.tr_to };
        let list = crate::translate::filter_languages("", side == 1);
        self.full.tr_picker_highlight = list.iter()
            .position(|l| l.code == cur).unwrap_or(0);
        // Scroll awal ke bahasa terpilih supaya kelihatan.
        let row = self.full.tr_picker_highlight / 2;
        self.full.tr_picker_scroll = (row as f32 * 32.0 - 32.0).max(0.0);
        self.focus_field("tr_search");
    }
    pub fn tr_close_picker(&mut self) {
        self.full.tr_picker = 0;
        self.full.tr_picker_pending.clear();
        self.full.focus = "";
        self.full.needs_draw = true;
    }
    fn tr_select_language(&mut self, code: &str) {
        let Some(lang) = crate::translate::language(code) else { return };
        if self.full.tr_picker == 1 {
            self.full.tr_from = lang.code.into();
            if lang.code != "auto" {
                self.full.tr_detected.clear();
            }
        } else if self.full.tr_picker == 2 {
            if lang.code == "auto" { return; }
            self.full.tr_to = lang.code.into();
        } else {
            return;
        }
        crate::translate::push_recent(&mut self.full.tr_recent, lang.code);
        self.full.tr_status.clear();
        self.full.save();
        self.tr_close_picker();
    }
    /* Rect picker + baris daftar; satu sumber draw+klik+wheel. */
    fn tr_picker_geom(&self, x: f32, w: f32)
        -> (f32, f32, f32, f32, f32, f32) {
        // (px, py, pw, ph, list_y, list_h)
        let px = x + 14.0;
        let py = 46.0;
        let pw = w - 28.0;
        let ph = (self.content_bottom() - py).max(120.0);
        (px, py, pw, ph, py + 86.0, (ph - 98.0).max(32.0))
    }
    fn tr_picker_list(&self) -> Vec<&'static crate::translate::Language> {
        crate::translate::filter_languages(
            &self.full.tr_search, self.full.tr_picker == 1)
    }
    fn tr_picker_max_scroll(&self, w: f32) -> f32 {
        let (_, _, _, _, _, list_h) = self.tr_picker_geom(0.0, w);
        let rows = (self.tr_picker_list().len() + 1) / 2;
        (rows as f32 * 32.0 - list_h).max(0.0)
    }
    fn draw_tr_text_box(&mut self, text: &str, placeholder: &str,
                        reading: &str, reading_label: &str,
                        bx: f32, by: f32, bw: f32, bh: f32,
                        scroll: &mut f32, a: f32, focused: bool) {
        if !bw.is_finite() || !bh.is_finite() || bw <= 0.0 || bh <= 0.0 {
            return;
        }
        self.rrect(bx, by, bw, bh, 14.0, color(0.11, 0.11, 0.12, a));
        if focused {
            self.rrect(bx, by, bw, bh, 14.0,
                       color(1.0, 1.0, 1.0, a * 0.05));
        }
        let show_reading = self.full.on("trReading") && !reading.is_empty();
        let text_h = if show_reading { (bh - 30.0).max(24.0) } else { bh };
        if text.is_empty() {
            self.txt(placeholder, bx + 14.0, by + 11.0, bw - 28.0,
                     13.5, false, GREY, a);
        } else {
            let content_h = self.wrap_height(text, (bw - 28.0).max(1.0),
                                              14.0, false);
            let visible_h = (text_h - 18.0).max(0.0);
            let max_scroll = if content_h.is_finite() {
                (content_h - visible_h).max(0.0)
            } else { 0.0 };
            *scroll = crate::translate::safe_scroll(*scroll, max_scroll);
            unsafe {
                self.rt.PushAxisAlignedClip(
                    &rect(bx + 6.0, by + 4.0, (bw - 12.0).max(0.0),
                          (text_h - 8.0).max(0.0)),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            self.text_wrap(text, bx + 14.0, by + 10.0 - *scroll,
                           bw - 28.0, 14.0, false,
                           color(1.0, 1.0, 1.0, a));
            unsafe { self.rt.PopAxisAlignedClip(); }
            if max_scroll > 0.0 {
                // Track bisa < 18 saat box kecil/animasi: thumb
                // minimum dibatasi track (crash v0.5.34 clamp
                // min 18 > max 8), bukan clamp buta.
                let track_h = (text_h - 16.0).max(0.0);
                if let Some(thumb_h) = crate::translate::scrollbar_thumb(
                    track_h, visible_h, content_h, 18.0) {
                let frac = (*scroll / max_scroll).clamp(0.0, 1.0);
                self.rrect(bx + bw - 7.0, by + 8.0, 3.0, track_h, 1.5,
                           color(1.0, 1.0, 1.0, a * 0.10));
                self.rrect(bx + bw - 7.0,
                           by + 8.0 + (track_h - thumb_h) * frac,
                           3.0, thumb_h, 1.5,
                           color(0.30, 0.85, 0.45, a * 0.8));
                }
            }
        }
        if show_reading {
            let ry = by + bh - 27.0;
            self.rrect(bx + 14.0, ry - 5.0, bw - 28.0, 1.0, 0.5,
                       color(1.0, 1.0, 1.0, a * 0.10));
            let label = format!("{reading_label}: ");
            let lw = self.measure_text(&label, 11.0, true);
            self.txt(&label, bx + 14.0, ry, lw + 2.0, 11.0, true,
                     (0.45, 0.85, 0.55), a);
            self.txt(&self.ellipsize(reading, 12.5, false,
                                     (bw - 28.0 - lw).max(30.0)),
                     bx + 14.0 + lw, ry - 1.0,
                     (bw - 28.0 - lw).max(30.0), 12.5, false,
                     (0.62, 0.92, 0.70), a);
        }
    }
    fn draw_tr_picker(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let (px, py, pw, ph, list_y, list_h) =
            self.tr_picker_geom(x + slide, w);
        self.rrect(px, py, pw, ph, 20.0, color(0.055, 0.055, 0.06, a));
        self.rrect_stroke(px, py, pw, ph, 20.0,
                          color(1.0, 1.0, 1.0, a * 0.12), 1.0);
        // Search + close
        let search_w = pw - 24.0 - 42.0;
        self.rrect(px + 12.0, py + 12.0, search_w, 34.0, 17.0,
                   color(0.11, 0.11, 0.12, a));
        if self.full.focus == "tr_search" {
            self.rrect_stroke(px + 12.0, py + 12.0, search_w, 34.0, 17.0,
                              color(0.30, 0.85, 0.45, a * 0.8), 1.4);
        }
        let side_name = if self.full.tr_picker == 1 { "source" } else { "target" };
        if self.full.tr_search.is_empty() {
            self.txt(&format!("Search {side_name} language…"),
                     px + 26.0, py + 21.0, search_w - 28.0,
                     13.5, false, GREY, a);
        } else {
            // Ekor teks + seleksi + caret (edit penuh di full_key).
            let text = self.full.tr_search.clone();
            let caret = self.full.tr_search_caret.min(text.len());
            let anchor = self.full.tr_search_anchor.min(text.len());
            let mut start = 0usize;
            while start < caret
                && self.measure_text(&text[start..caret], 13.5, false)
                    > search_w - 34.0 {
                start += text[start..].chars().next()
                    .map(|c| c.len_utf8()).unwrap_or(1);
            }
            let shown = &text[start..];
            let (lo, hi) = (anchor.min(caret), anchor.max(caret));
            if hi > lo && hi > start {
                let sel_lo = lo.max(start);
                let sx = px + 26.0
                    + self.measure_text(&text[start..sel_lo], 13.5, false);
                let sw = self.measure_text(&text[sel_lo..hi], 13.5, false);
                self.rrect(sx, py + 18.0, sw.max(2.0), 22.0, 4.0,
                           color(0.16, 0.45, 0.85, a * 0.75));
            }
            self.txt(shown, px + 26.0, py + 21.0, search_w - 28.0,
                     13.5, false, (1.0, 1.0, 1.0), a);
            if self.full.focus == "tr_search"
                && (now_tick() / 530) % 2 == 0 {
                let cx = px + 26.0
                    + self.measure_text(&text[start..caret], 13.5, false);
                self.line(cx + 1.0, py + 19.0, cx + 1.0, py + 39.0, 1.6,
                          color(1.0, 1.0, 1.0, a));
            }
        }
        self.pressable(px + pw - 46.0, py + 12.0, 34.0, 34.0, 17.0,
                       (1.0, 0.27, 0.23));
        self.circle(px + pw - 29.0, py + 29.0, 15.0,
                    color(1.0, 1.0, 1.0, a * 0.10), true);
        self.txt_c("×", px + pw - 43.0, py + 20.0, 28.0, 16.0, false,
                   (0.85, 0.85, 0.88), a);
        // Recent chips
        let mut rx = px + 12.0;
        self.txt("Recent", rx, py + 58.0, 52.0, 11.0, true, GREY, a);
        rx += 54.0;
        for code in self.full.tr_recent.clone().iter().take(4) {
            let Some(lang) = crate::translate::language(code) else { continue };
            if self.full.tr_picker == 2 && lang.code == "auto" { continue; }
            let cw = (self.measure_text(lang.name, 11.5, true) + 22.0)
                .min(px + pw - 12.0 - rx);
            if cw < 44.0 { break; }
            self.btn(&self.ellipsize(lang.name, 11.5, true, cw - 16.0),
                     rx, py + 52.0, cw, 26.0,
                     (0.05, 0.20, 0.10), (0.55, 0.95, 0.65), a);
            rx += cw + 7.0;
        }
        // Daftar alfabetis 2 kolom, scroll.
        let list = self.tr_picker_list();
        let cur = if self.full.tr_picker == 1 {
            self.full.tr_from.clone()
        } else {
            self.full.tr_to.clone()
        };
        let col_w = (pw - 24.0 - 8.0) / 2.0;
        let max_scroll = self.tr_picker_max_scroll(self.w);
        self.full.tr_picker_scroll = crate::translate::safe_scroll(
            self.full.tr_picker_scroll, max_scroll);
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(px + 8.0, list_y, (pw - 16.0).max(0.0),
                      list_h.max(0.0)),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        if list.is_empty() {
            self.txt_c("No language matches your search.",
                       px + 12.0, list_y + 12.0, pw - 24.0,
                       13.0, false, GREY, a);
        }
        for (i, lang) in list.iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            let bx = px + 12.0 + col as f32 * (col_w + 8.0);
            let by = list_y + row as f32 * 32.0
                - self.full.tr_picker_scroll;
            if by + 30.0 < list_y || by > list_y + list_h { continue; }
            let sel = lang.code == cur;
            let hl = i == self.full.tr_picker_highlight;
            self.pressable(bx, by, col_w, 30.0, 12.0,
                           (0.30, 0.85, 0.45));
            self.rrect(bx, by, col_w, 30.0, 12.0,
                       color(if sel { 0.08 } else if hl { 0.16 } else { 0.11 },
                             if sel { 0.30 } else if hl { 0.17 } else { 0.11 },
                             if sel { 0.16 } else if hl { 0.18 } else { 0.12 },
                             a));
            if sel || hl {
                self.rrect_stroke(bx, by, col_w, 30.0, 12.0,
                    color(0.30, 0.85, 0.45, a * if sel { 0.95 } else { 0.45 }),
                    1.3);
            }
            self.txt(&self.ellipsize(lang.name, 13.0, sel, col_w - 42.0),
                     bx + 12.0, by + 8.0, col_w - 42.0, 13.0, sel,
                     (1.0, 1.0, 1.0), a);
            if sel {
                self.txt_c("✓", bx + col_w - 30.0, by + 7.0, 22.0,
                           14.0, true, (0.45, 0.95, 0.60), a);
            }
        }
        unsafe { self.rt.PopAxisAlignedClip(); }
        if max_scroll > 0.0 {
            let track_h = (list_h - 6.0).max(0.0);
            let content_h = ((list.len() + 1) / 2) as f32 * 32.0;
            if let Some(thumb_h) = crate::translate::scrollbar_thumb(
                track_h, list_h, content_h, 24.0) {
            let frac = (self.full.tr_picker_scroll / max_scroll)
                .clamp(0.0, 1.0);
            self.rrect(px + pw - 8.0, list_y + 3.0, 3.0, track_h, 1.5,
                       color(1.0, 1.0, 1.0, a * 0.10));
            self.rrect(px + pw - 8.0,
                       list_y + 3.0 + (track_h - thumb_h) * frac,
                       3.0, thumb_h, 1.5,
                       color(0.30, 0.85, 0.45, a * 0.85));
            }
        }
    }

    /* Kartu selector bahasa opsi B: label FROM/TO kecil, nama
       bahasa, chevron vektor proper di kanan. Radius luar 18,
       sisi dalam (menghadap swap) 8. */
    fn draw_tr_selector(&mut self, label: &str, name: &str,
                        bx: f32, by: f32, bw: f32, bh: f32,
                        inner_right: bool, a: f32) {
        self.pressable(bx, by, bw, bh, 18.0, (0.30, 0.85, 0.45));
        let (mx, my) = self.full.mouse;
        let hov = mx >= bx && mx <= bx + bw && my >= by && my <= by + bh;
        let bg = if hov { (0.13, 0.13, 0.14) } else { (0.085, 0.085, 0.09) };
        self.rrect(bx, by, bw, bh, 18.0, color(bg.0, bg.1, bg.2, a));
        // Kecilkan radius sisi dalam: strip sewarna di tepi dalam.
        let strip_x = if inner_right { bx + bw - 18.0 } else { bx };
        self.rrect(strip_x, by, 18.0, bh, 8.0,
                   color(bg.0, bg.1, bg.2, a));
        self.rrect_stroke(bx, by, bw, bh, 18.0,
                          color(1.0, 1.0, 1.0, a * 0.10), 1.0);
        self.txt(label, bx + 16.0, by + 8.0, bw - 52.0, 10.0, true,
                 (0.45, 0.45, 0.48), a);
        self.txt(&self.ellipsize(name, 16.0, true, bw - 56.0),
                 bx + 16.0, by + 24.0, bw - 52.0, 16.0, true,
                 (1.0, 1.0, 1.0), a);
        // Chevron vektor (bukan glyph v kecil).
        let (ccx, ccy) = (bx + bw - 24.0, by + bh / 2.0);
        let c = color(0.65, 0.65, 0.68, a);
        self.line(ccx - 6.0, ccy - 3.5, ccx, ccy + 3.5, 2.2, c);
        self.line(ccx, ccy + 3.5, ccx + 6.0, ccy - 3.5, 2.2, c);
    }
    fn draw_translate(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let (pad, lang_y, lang_h, src_w, swap_w, box_y, box_h,
             script_y, actions_y, actions_h, out_y, out_h) =
            self.tr_geom(self.w);
        let cx0 = x + pad + slide;
        let content_w = self.w - pad * 2.0;
        let from = self.tr_lang(&self.full.tr_from);
        let to = self.tr_lang(&self.full.tr_to);
        // Source / swap / target di kedua mode.
        let from_label = if from.code == "auto"
            && !self.full.tr_detected.is_empty() {
            format!("Auto · {}",
                    self.tr_lang(&self.full.tr_detected).name)
        } else {
            from.name.to_string()
        };
        let _ = swap_w;
        let card_w = (content_w - 44.0) / 2.0;
        self.draw_tr_selector("FROM", &from_label, cx0, lang_y,
                              card_w, lang_h, true, a);
        self.draw_tr_selector("TO", to.name, cx0 + card_w + 44.0,
                              lang_y, card_w, lang_h, false, a);
        // Swap lingkaran hijau tegas + ring gelap di tengah.
        let swap_cx = cx0 + card_w + 22.0;
        let swap_cy = lang_y + lang_h / 2.0;
        self.pressable(swap_cx - 22.0, swap_cy - 22.0, 44.0, 44.0,
                       22.0, PAGE_COLORS[13]);
        self.circle(swap_cx, swap_cy, 24.0,
                    color(0.02, 0.02, 0.02, a), true);
        self.circle(swap_cx, swap_cy, 21.0,
                    color(0.09, 0.64, 0.29, a), true);
        self.txt_c("⇄", swap_cx - 22.0, swap_cy - 12.0, 44.0,
                   18.0, true, (1.0, 1.0, 1.0), a);
        // Kotak input/output.
        let (in_x, in_w, out_x, out_w) = if self.page_full {
            (cx0, src_w, cx0 + content_w - src_w, src_w)
        } else {
            (cx0, content_w, cx0, content_w)
        };
        let src_reading = if from.non_latin {
            self.full.tr_in_reading.clone()
        } else { String::new() };
        let src_label = from.reading.unwrap_or("Reading");
        let mut in_scroll = self.full.tr_in_scroll;
        let in_text = self.full.tr_in.clone();
        self.draw_tr_text_box(&in_text, "Paste or type text to translate…",
            &src_reading, src_label, in_x, box_y, in_w, box_h,
            &mut in_scroll, a, self.full.focus == "tr_in");
        self.full.tr_in_scroll = in_scroll;
        let out_text = if self.full.tr_busy || self.full.tr_out.is_empty() {
            String::new()
        } else {
            self.tr_display_out()
        };
        let out_placeholder = if self.full.tr_busy {
            "Translating…"
        } else {
            "Translation… you can edit it before copying"
        };
        let out_reading = if self.tr_reading_visible() {
            if !self.full.tr_out_reading.is_empty() {
                let stale = if self.full.tr_reading_stale {
                    " (generated)"
                } else { "" };
                format!("{}{stale}", self.full.tr_out_reading)
            } else {
                self.full.tr_status.clone()
            }
        } else { String::new() };
        let out_label = to.reading.unwrap_or("Reading");
        let mut out_scroll = self.full.tr_out_scroll;
        self.draw_tr_text_box(&out_text, out_placeholder, &out_reading, out_label,
            out_x, out_y, out_w, out_h, &mut out_scroll, a,
            self.full.focus == "tr_out");
        self.full.tr_out_scroll = out_scroll;
        // Baris script (Japanese/Chinese) + reading toggle/status.
        if self.tr_has_script_row() || self.page_full {
            let seg_w = if self.page_full { 340.0 } else { 300.0 };
            if self.full.tr_to == "ja" {
                let cur = self.full.value("trJapaneseScript");
                let opts = [("mixed", "Kanji + Kana"),
                            ("kana", "Kana only"), ("romaji", "Romaji")];
                let ow = seg_w / 3.0;
                self.rrect(cx0, script_y, seg_w, 28.0, 14.0,
                           color(0.11, 0.11, 0.12, a));
                for (i, (val, label)) in opts.iter().enumerate() {
                    let bx = cx0 + i as f32 * ow;
                    if cur == *val {
                        self.rrect(bx + 2.0, script_y + 2.0, ow - 4.0,
                                   24.0, 12.0, color(0.08, 0.45, 0.20, a));
                    }
                    self.pressable(bx, script_y, ow, 28.0, 14.0,
                                   (0.30, 0.85, 0.45));
                    self.txt_c(label, bx, script_y + 7.0, ow, 11.5,
                               cur == *val, (1.0, 1.0, 1.0), a);
                }
            } else if self.full.tr_to == "zh-CN"
                || self.full.tr_to == "zh-TW" {
                let opts = [("zh-CN", "Simplified"),
                            ("zh-TW", "Traditional")];
                let ow = seg_w / 2.0;
                self.rrect(cx0, script_y, seg_w, 28.0, 14.0,
                           color(0.11, 0.11, 0.12, a));
                for (i, (val, label)) in opts.iter().enumerate() {
                    let bx = cx0 + i as f32 * ow;
                    if self.full.tr_to == *val {
                        self.rrect(bx + 2.0, script_y + 2.0, ow - 4.0,
                                   24.0, 12.0, color(0.08, 0.45, 0.20, a));
                    }
                    self.pressable(bx, script_y, ow, 28.0, 14.0,
                                   (0.30, 0.85, 0.45));
                    self.txt_c(label, bx, script_y + 7.0, ow, 11.5,
                               self.full.tr_to == *val,
                               (1.0, 1.0, 1.0), a);
                }
            }
            // Status detected / reading unavailable di tengah.
            let status = if !self.full.tr_detected.is_empty()
                && self.full.tr_from == "auto" {
                format!("Detected: {}",
                    self.tr_lang(&self.full.tr_detected).name)
            } else if self.full.tr_from == self.full.tr_to
                && self.full.tr_from != "auto" {
                "Same language".to_string()
            } else { String::new() };
            if !status.is_empty() && self.page_full {
                self.txt_c(&status, cx0 + seg_w + 8.0, script_y + 7.0,
                           content_w - seg_w - 158.0, 11.5, false,
                           GREY, a);
            }
            if self.page_full {
                let on = self.full.on("trReading");
                self.btn(if on { "Reading: On" } else { "Reading: Off" },
                         cx0 + content_w - 142.0, script_y, 142.0, 28.0,
                         if on { (0.05, 0.20, 0.10) }
                         else { (0.17, 0.17, 0.18) },
                         if on { (0.55, 0.95, 0.65) }
                         else { (1.0, 1.0, 1.0) }, a);
            }
        }
        // Baris aksi.
        if self.page_full {
            let labels: [(&str, f32); 6] = [
                ("Translate", 112.0), ("Paste clipboard", 112.0),
                ("Copy result", 92.0), ("Copy reading", 104.0),
                ("Copy both", 92.0), ("Clear", 71.0)];
            let mut bx = cx0;
            for (label, bw) in labels {
                let bg = if label == "Translate" {
                    (0.08, 0.45, 0.20)
                } else { (0.17, 0.17, 0.18) };
                self.btn(label, bx, actions_y, bw, actions_h,
                         bg, (1.0, 1.0, 1.0), a);
                bx += bw + 9.0;
            }
        } else {
            let on = self.full.on("trReading");
            let labels: [(&str, f32); 7] = [
                ("Translate", 78.0), ("Paste", 58.0), ("Copy", 52.0),
                ("Copy reading", 88.0), ("Both", 50.0),
                ("Clear", 52.0), (if on { "Aa ✓" } else { "Aa" }, 40.0)];
            let mut bx = cx0;
            for (label, bw) in labels {
                let bg = if label == "Translate" {
                    (0.08, 0.45, 0.20)
                } else if label.starts_with("Aa") && on {
                    (0.05, 0.20, 0.10)
                } else { (0.17, 0.17, 0.18) };
                self.btn(label, bx, actions_y, bw, actions_h,
                         bg, (1.0, 1.0, 1.0), a);
                bx += bw + 6.0;
            }
        }
        if self.full.tr_picker != 0 {
            self.draw_tr_picker(x, w, a, slide);
        }
    }
}

/* ================= interaksi ================= */

pub fn hit(cx: f32, cy: f32, x: f32, y: f32, w: f32, h: f32) -> bool {
    cx >= x && cx <= x + w && cy >= y && cy <= y + h
}

impl State {
    pub fn full_wheel(&mut self, delta: f32) {
        let x = (WIN_W as f32 - self.w) / 2.0;
        let (dx, dy, dock_w) = self.dock_geom(x, self.w, self.h);
        let (mx, my) = self.full.mouse;
        // Picker bahasa Translate: wheel scroll daftar, bukan dock/page.
        if self.page == 13 && self.full.tr_picker != 0 {
            let max = self.tr_picker_max_scroll(self.w);
            self.full.tr_picker_scroll =
                (self.full.tr_picker_scroll - delta / 120.0 * 56.0)
                    .clamp(0.0, max);
            self.full.needs_draw = true;
            return;
        }
        // Wheel di kotak input/output Translate: scroll teks panjang.
        if self.page == 13 {
            let (pad, _, _, src_w, _, box_y, box_h, _, _, _, out_y, out_h) =
                self.tr_geom(self.w);
            let cx0 = x + pad;
            let content_w = self.w - pad * 2.0;
            let (in_x, in_w, out_x, out_w) = if self.page_full {
                (cx0, src_w, cx0 + content_w - src_w, src_w)
            } else {
                (cx0, content_w, cx0, content_w)
            };
            if hit(mx, my, in_x, box_y, in_w, box_h) {
                self.full.tr_in_scroll =
                    (self.full.tr_in_scroll - delta / 120.0 * 42.0).max(0.0);
                self.full.needs_draw = true;
                return;
            }
            if hit(mx, my, out_x, out_y, out_w, out_h) {
                self.full.tr_out_scroll =
                    (self.full.tr_out_scroll - delta / 120.0 * 42.0).max(0.0);
                self.full.needs_draw = true;
                return;
            }
        }
        // Wheel di atas tray lampiran = scroll tray horizontal.
        if self.page == 5 && self.full.ai_chat
            && !self.full.ai_attach.is_empty()
            && my >= self.h - 134.0 && my <= self.h - 88.0
            && mx >= x + 34.0 && mx <= x + self.w - 34.0 {
            let content_w = self.full.ai_attach.len() as f32 * 156.0 - 8.0;
            let max_scroll = (content_w - (self.w - 68.0)).max(0.0);
            self.full.ai_attach_scroll =
                (self.full.ai_attach_scroll - delta / 120.0 * 62.0)
                    .clamp(0.0, max_scroll);
            self.full.needs_draw = true;
            return;
        }
        if my >= dy && my <= dy + 58.0 && mx >= dx && mx <= dx + dock_w && self.page != 5 {
            self.full.dock_scroll = (self.full.dock_scroll - delta / 120.0 * 62.0).max(0.0);
        } else if self.page == 0 && self.lyrics_on
            && {
                let (lx, lw, top, bottom) = self.lyric_view();
                mx >= lx - 16.0 && mx <= lx + lw
                    && my >= top && my <= bottom
            } {
            // Wheel di kolom lirik: scroll manual + hold 4 dtk.
            self.lyric_scroll =
                (self.lyric_scroll - delta / 120.0 * 56.0).max(0.0);
            self.lyric_hold_until = now_tick() + 4000;
        } else if self.page == 3 {
            self.full.shelf_scroll =
                (self.full.shelf_scroll - delta / 120.0 * 56.0).max(0.0);
        } else {
            self.full.page_scroll =
                (self.full.page_scroll - delta / 120.0 * 56.0).max(0.0);
        }
        self.full.needs_draw = true;
    }
    /* Swipe dua jari horizontal (WM_MOUSEHWHEEL / Shift+wheel):
       di atas dock = scroll dock, di panel = ganti halaman
       (akumulasi + cooldown, sama WebView). Delta positif =
       swipe kiri = halaman berikutnya. */
    pub fn full_hwheel(&mut self, delta: f32) {
        if !self.expanded || self.full.all_open
            || (self.page == 13 && self.full.tr_picker != 0) {
            return;
        }
        let x = (WIN_W as f32 - self.w) / 2.0;
        let (dx, dy, dock_w) = self.dock_geom(x, self.w, self.h);
        let (mx, my) = self.full.mouse;
        // Swipe horizontal di atas tray = scroll tray, bukan
        // ganti halaman.
        if self.page == 5 && self.full.ai_chat
            && !self.full.ai_attach.is_empty()
            && my >= self.h - 134.0 && my <= self.h - 88.0
            && mx >= x + 34.0 && mx <= x + self.w - 34.0 {
            let content_w = self.full.ai_attach.len() as f32 * 156.0 - 8.0;
            let max_scroll = (content_w - (self.w - 68.0)).max(0.0);
            self.full.ai_attach_scroll =
                (self.full.ai_attach_scroll + delta / 120.0 * 62.0)
                    .clamp(0.0, max_scroll);
            self.full.needs_draw = true;
            return;
        }
        if self.page != 5 && my >= dy && my <= dy + 58.0
            && mx >= dx && mx <= dx + dock_w {
            self.full.dock_scroll =
                (self.full.dock_scroll + delta / 120.0 * 62.0).max(0.0);
            self.full.needs_draw = true;
            return;
        }
        let now = now_tick();
        if now < self.full.swipe_until {
            return;
        }
        if self.full.swipe_acc * delta < 0.0 {
            self.full.swipe_acc = 0.0;
        }
        self.full.swipe_acc += delta;
        if self.full.swipe_acc.abs() >= 200.0 {
            let dir: i32 = if self.full.swipe_acc > 0.0 { 1 } else { -1 };
            self.full.swipe_acc = 0.0;
            self.full.swipe_until = now + 450;
            let pages = self.visible_pages();
            let cur = pages.iter().position(|&p| p == self.page).unwrap_or(0);
            let next_i = (cur as i32 + dir).clamp(0, pages.len() as i32 - 1) as usize;
            let next = pages[next_i];
            if next != self.page {
                self.goto(next);
                // Dock mengikuti halaman aktif supaya labelnya kelihatan.
                let view_w = dock_w - 227.0;
                let slot_x = next_i as f32 * 62.0;
                if slot_x < self.full.dock_scroll {
                    self.full.dock_scroll = slot_x;
                } else if slot_x + 62.0 > self.full.dock_scroll + view_w {
                    self.full.dock_scroll = slot_x + 62.0 - view_w;
                }
            }
            self.full.needs_draw = true;
        }
    }
    pub fn full_drag(&mut self, cx: f32, cy: f32) {
        let (sx, sy, start, _) = self.full.drag_start;
        let moved = (cx - sx).abs() + (cy - sy).abs() > 5.0;
        self.full.drag_start.3 = moved;
        if !moved {
            return;
        }
        match self.drag {
            Drag::DockScroll => {
                self.full.dock_scroll = (start + (sx - cx)).max(0.0);
            }
            Drag::TranslatePicker => {
                let max = self.tr_picker_max_scroll(self.w);
                self.full.tr_picker_scroll =
                    (start + (sy - cy)).clamp(0.0, max);
            }
            Drag::ListScroll => {
                if self.page == 3 {
                    self.full.shelf_scroll = (start + (sy - cy)).max(0.0);
                } else {
                    self.full.page_scroll = (start + (sy - cy)).max(0.0);
                }
            }
            _ => {}
        }
        self.full.needs_draw = true;
    }
    pub fn full_drag_end(&mut self) {
        if self.drag == Drag::TranslatePicker {
            if !self.full.drag_start.3
                && !self.full.tr_picker_pending.is_empty() {
                let code = self.full.tr_picker_pending.clone();
                self.tr_select_language(&code);
            } else {
                self.full.tr_picker_pending.clear();
            }
            return;
        }
        // Dipanggil dari drag_end utama lewat full_click ulang bila
        // dock tidak digeser (klik halaman).
        if self.drag == Drag::DockScroll && !self.full.drag_start.3 {
            let (cx, cy, _, _) = self.full.drag_start;
            let x = (WIN_W as f32 - self.w) / 2.0;
            let (dx, dy, dock_w) = self.dock_geom(x, self.w, self.h);
            let view_x = dx + 98.0;
            let view_w = dock_w - 227.0;
            if cx >= view_x && cx <= view_x + view_w && cy >= dy && cy <= dy + 58.0 {
                let idx = ((cx - view_x + self.full.dock_scroll) / 62.0) as usize;
                let pages = self.visible_pages();
                if idx < pages.len() {
                    self.goto(pages[idx]);
                }
            }
        }
    }

    /* Mouse-up tanpa drag pada baris Shelf = klik biasa
       (open/copy sesuai setting shelfClick), sama seperti
       sebelum drag-out ada. */
    pub fn shelf_row_click(&mut self) {
        if let Some(i) = self.full.shelf_drag_idx.take() {
            if i < self.full.shelf.len() {
                let path = self.full.shelf[i].clone();
                if self.full.value("shelfClick") == "copy" {
                    clip_set(&path);
                    self.toast("Path copied", &truncate(&path, 48));
                } else {
                    open_path(&path);
                }
            }
        }
        self.full.shelf_ole_started = false;
        self.full.needs_draw = true;
    }
    /* Selesai drag-out OLE (dipanggil wndproc setelah
       DoDragDrop kembali, borrow STATE diambil lagi).
       Copy berhasil: toast pill. Cancel: diam, Shelf utuh.
       Gagal: path disalin ke clipboard + toast fallback,
       tidak ada yang terhapus. */
    pub fn shelf_drag_finish(&mut self, path: &str,
                             result: crate::dragout::ShelfDragResult) {
        use crate::dragout::ShelfDragResult as R;
        self.drag = Drag::None;
        self.full.shelf_drag_idx = None;
        self.full.shelf_ole_started = false;
        match result {
            R::Copied => {
                self.toast_pill("Copied",
                                "Original stays on your Shelf", 3500);
            }
            R::Cancelled => {}
            R::Failed => {
                clip_set(path);
                self.toast_pill("Drag-out failed",
                                "Path copied instead", 3500);
            }
        }
        self.full.needs_draw = true;
    }

    /* Layout DirectWrite editor Quick Notes (rata kiri, wrap).
       Teks, highlight, caret, dan hit-test mouse memakai layout
       yang sama persis, jadi posisi caret selalu nempel teks
       (termasuk baris wrap panjang). */
    pub fn note_layout(&self, note: &str, ew: f32) -> Option<IDWriteTextLayout> {
        unsafe {
            let fmt = self.dwrite.CreateTextFormat(
                w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL,
                14.5, w!("en-us")).ok()?;
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let wide: Vec<u16> = note.encode_utf16().collect();
            self.dwrite.CreateTextLayout(&wide, &fmt, ew - 28.0, 400.0).ok()
        }
    }
    pub fn note_utf16(note: &str, byte: usize) -> u32 {
        note[..byte.min(note.len())].encode_utf16().count() as u32
    }
    pub fn note_byte_from_utf16(note: &str, idx16: usize) -> usize {
        let mut acc = 0usize;
        for (bi, ch) in note.char_indices() {
            if acc >= idx16 { return bi; }
            acc += ch.len_utf16();
            if acc > idx16 { return bi + ch.len_utf8(); }
        }
        note.len()
    }

    /* Offset byte terdekat dari titik mouse di editor Quick Notes,
       hit-test layout yang sama dengan yang digambar. Dipakai klik
       kursor + drag block teks; titik di luar editor di-clamp ke
       karakter terdekat supaya drag keluar tetap mulus. */
    pub fn note_offset_at(&self, cx: f32, cy: f32) -> usize {
        let x = (WIN_W as f32 - self.w) / 2.0;
        let pad = 26.0;
        let side_w = if self.page_full { 188.0 } else { 148.0 };
        let ex = x + pad + side_w + 12.0;
        let ew = self.w - pad * 2.0 - side_w - 12.0;
        let note = self.full.notes.get(self.full.note_idx)
            .cloned().unwrap_or_default();
        if note.is_empty() { return 0; }
        let Some(layout) = self.note_layout(&note, ew) else {
            return note.len();
        };
        unsafe {
            let mut trailing = windows::core::BOOL(0);
            let mut inside = windows::core::BOOL(0);
            let mut m = DWRITE_HIT_TEST_METRICS::default();
            if layout.HitTestPoint(cx - ex - 14.0, cy - 64.0,
                                   &mut trailing, &mut inside, &mut m).is_ok() {
                let idx16 = m.textPosition as usize
                    + if trailing.as_bool() { 1 } else { 0 };
                return Self::note_byte_from_utf16(&note, idx16);
            }
        }
        note.len()
    }

    pub fn full_click(&mut self, cx: f32, cy: f32) -> bool {
        let x = (WIN_W as f32 - self.w) / 2.0;
        let w = self.w;
        let yo = if self.page == 10 {
            if self.page_full { self.full_y() / 2.0 } else { -8.0 }
        } else { self.full_y() };
        match self.page {
            1 => {
                let (lx, lw, rx, rw, top) = self.pomo_geom(x, w);
                let ry = if self.page_full { top + 23.0 } else { top };
                let start_x = rx + rw - 124.0;
                if hit(cx, cy, start_x, ry, 84.0, 34.0) {
                    self.full.pomo_anim_from_running = self.pomo_running;
                    self.full.pomo_anim_at = now_tick();
                    self.pomo_running = !self.pomo_running;
                    // Start manual = pilihan sudah diambil,
                    // toast aksi Pomodoro tidak diperlukan lagi.
                    self.clear_toast_action(&ToastAction::PomoFocusDone);
                    self.clear_toast_action(&ToastAction::PomoBreakDone);
                    return true;
                }
                if hit(cx, cy, rx + rw - 30.0, ry, 30.0, 34.0) {
                    self.pomo_running = false;
                    self.pomo_left = self.pomo_total();
                    self.clear_toast_action(&ToastAction::PomoFocusDone);
                    self.clear_toast_action(&ToastAction::PomoBreakDone);
                    return true;
                }
                // Klik label mode = skip Focus/Break (manual:
                // sinkronkan detektor fase supaya tidak memicu
                // toast "Focus/Break done" palsu; toast hanya
                // dari expiry alami timer di step utama).
                if hit(cx, cy, lx, top, lw - 18.0, 22.0) {
                    self.pomo_running = false;
                    self.pomo_focus = !self.pomo_focus;
                    self.full.prev_pomo_focus = self.pomo_focus;
                    self.full.pomo_extra_focus = false;
                    self.pomo_left = self.pomo_total();
                    self.clear_toast_action(&ToastAction::PomoFocusDone);
                    self.clear_toast_action(&ToastAction::PomoBreakDone);
                    return true;
                }
                false
            }
            2 => {
                for i in 0..3 {
                    let (bx, by, bw, bh) = self.water_btn(x, i);
                    if hit(cx, cy, bx, by, bw, bh) {
                        match i {
                            0 => { self.water_ml += 250;
                                   save_state(self.water_ml, &self.todos);
                                   self.full.water_snooze_at = 0;
                                   self.clear_toast_action(
                                       &ToastAction::Water); }
                            1 => self.open_settings(),
                            _ => {
                                let cur = self.full.on("waterReminder");
                                self.full.set.insert("waterReminder".into(), !cur);
                                self.full.toggle_anim = Some((
                                    Self::toggle_key_hash("waterReminder-main"),
                                    now_tick(), !cur));
                                self.full.save();
                            }
                        }
                        return true;
                    }
                }
                let (lx, _lw, rcx, rcy, rr) = self.water_geom(x, w);
                let top = if self.page_full { 92.0 } else { 48.0 };
                if (cx - rcx).powi(2) + (cy - rcy).powi(2) <= rr * rr {
                    self.water_ml += 500;
                    save_state(self.water_ml, &self.todos);
                    self.full.water_snooze_at = 0;
                    self.clear_toast_action(&ToastAction::Water);
                    return true;
                }
                if hit(cx, cy, lx, top, 90.0, 48.0) {
                    self.water_ml = 0;
                    save_state(self.water_ml, &self.todos);
                    return true;
                }
                false
            }
            3 => {
                let (dx, dy, dw, dh) = self.shelf_geom(x, w);
                if self.full.shelf_confirm {
                    let cw = 340.0f32.min(dw - 32.0);
                    let cx0 = dx + (dw - cw) / 2.0;
                    let cy0 = dy + dh / 2.0 - 26.0;
                    if hit(cx, cy, cx0 + cw - 152.0, cy0 + 11.0, 68.0, 30.0) {
                        // Clear: vacuum semua baris berurutan ke trash.
                        self.full.shelf_confirm = false;
                        self.full.shelf_clear_at = Some(now_tick());
                        self.full.needs_draw = true;
                    } else if hit(cx, cy, cx0 + cw - 76.0, cy0 + 11.0, 68.0, 30.0) {
                        self.full.shelf_confirm = false;
                    }
                    return true;
                }
                if !self.full.shelf.is_empty()
                    && hit(cx, cy, dx + dw - 38.0, dy + 8.0, 30.0, 30.0) {
                    self.full.shelf_confirm = true;
                    return true;
                }
                let list_top = dy + 8.0;
                let idx = ((cy - list_top + self.full.shelf_scroll) / 30.0) as i32;
                if cy >= list_top && cy <= dy + dh - 8.0 && idx >= 0
                    && (idx as usize) < self.full.shelf.len()
                    && cx >= dx + 14.0 && cx <= dx + dw - 14.0 {
                    let i = idx as usize;
                    let rw = dw - 28.0;
                    let ctrl = if i == 0 { 112.0 } else { 76.0 };
                    let copy_x = dx + 14.0 + rw - ctrl + 6.0;
                    if cx >= copy_x + 30.0 && cx <= copy_x + 58.0 {
                        // Hapus: ghost vacuum lurus ke trash.
                        let path = self.full.shelf.remove(i);
                        let from_y = list_top + i as f32 * 30.0
                            - self.full.shelf_scroll;
                        self.full.shelf_ghosts.push((path, now_tick(), from_y));
                        self.full.save();
                        self.full.needs_draw = true;
                    } else if cx >= copy_x && cx <= copy_x + 28.0 {
                        let path = self.full.shelf[i].clone();
                        clip_set(&path);
                        self.toast("Path copied", &truncate(&path, 48));
                    } else {
                        // Badan baris: kandidat drag-out OLE.
                        // Aksi klik (open/copy sesuai shelfClick)
                        // ditunda ke mouse-up bila tidak melewati
                        // threshold drag, supaya klik tetap jalan
                        // persis seperti sebelumnya.
                        self.drag = Drag::ShelfDragOut;
                        self.full.shelf_drag_idx = Some(i);
                        self.full.shelf_ole_started = false;
                        self.full.drag_start =
                            (cx, cy, self.full.shelf_scroll, false);
                    }
                    return true;
                }
                self.start_list_drag(cx, cy);
                true
            }
            4 => {
                self.todo_ensure();
                let (lx, lw, mx0, mw, cal_x, cal_w, top, bottom) =
                    self.todo_geom(x, w);
                // Tombol kalender lingkaran: minimize/restore.
                if (cx - (lx + lw - 17.0)).hypot(cy - (top + 22.0)) <= 19.0 {
                    self.full.todo_cal_min = !self.full.todo_cal_min;
                    let v = self.full.todo_cal_min;
                    self.full.set.insert("todoCalMin".into(), v);
                    self.full.save();
                    return true;
                }
                let add_w = if lw > 180.0 { 108.0 } else { 76.0 };
                if hit(cx, cy, lx, top + 84.0, add_w, 32.0) {
                    self.full.todo_adding = !self.full.todo_adding;
                    self.full.todo_edit = None;
                    if self.full.todo_adding {
                        self.full.todo_input.clear();
                        self.full.page_scroll = 0.0;
                        self.focus_field("todo");
                    }
                    return true;
                }
                if hit(cx, cy, lx + add_w + 9.0, top + 84.0, add_w, 32.0) {
                    if let Some(i) = self.full.todo_sel {
                        if i < self.todos.len() {
                            self.full.todo_edit = Some(i);
                            self.full.todo_adding = false;
                            self.full.todo_input = self.todos[i].1.clone();
                            self.focus_field("todo");
                        }
                    }
                    return true;
                }
                if hit(cx, cy, lx, top + 126.0, 62.0, 28.0) {
                    self.full.todo_week = true;
                    return true;
                }
                if hit(cx, cy, lx + 65.0, top + 126.0, 62.0, 28.0) {
                    self.full.todo_week = false;
                    return true;
                }
                // Kalender / rail.
                if self.full.todo_cal_min {
                    if hit(cx, cy, cal_x, top, cal_w, bottom - top) {
                        self.full.todo_cal_min = false;
                        self.full.set.insert("todoCalMin".into(), false);
                        self.full.save();
                        return true;
                    }
                } else {
                    // – minimize, ‹ › ganti bulan.
                    for i in 0..3 {
                        if hit(cx, cy, cal_x + cal_w - 84.0 + i as f32 * 28.0,
                               top - 4.0, 28.0, 28.0) {
                            match i {
                                0 => {
                                    self.full.todo_cal_min = true;
                                    self.full.set.insert("todoCalMin".into(), true);
                                    self.full.save();
                                }
                                _ => {
                                    let (mut yy, mut mm) = self.full.todo_cal_ym;
                                    mm += if i == 1 { -1 } else { 1 };
                                    if mm < 1 { mm = 12; yy -= 1; }
                                    if mm > 12 { mm = 1; yy += 1; }
                                    self.full.todo_cal_ym = (yy, mm);
                                }
                            }
                            return true;
                        }
                    }
                    let cell = cal_w / 7.0;
                    let rows = if self.full.todo_week { 1 } else { 6 };
                    let row_h = if self.full.todo_week { 34.0 } else { 25.0 };
                    if cx >= cal_x && cx <= cal_x + cal_w
                        && cy >= top + 52.0
                        && cy <= top + 52.0 + rows as f32 * row_h {
                        let col = ((cx - cal_x) / cell) as i64;
                        let row = ((cy - top - 52.0) / row_h) as i64;
                        let (cy_y, cy_m) = self.full.todo_cal_ym;
                        let first = days_from_civil(cy_y, cy_m, 1);
                        let wk_off = if self.full.value("weekStart") == "sunday" { 4 } else { 3 };
                        let grid_start = if self.full.todo_week {
                            let sel = self.full.todo_selected;
                            sel - (sel + wk_off).rem_euclid(7)
                        } else {
                            first - (first + wk_off).rem_euclid(7)
                        };
                        let date = grid_start + row * 7 + col;
                        self.full.todo_selected = date;
                        let (yy, mm, _) = civil_from_days(date);
                        self.full.todo_cal_ym = (yy, mm);
                        self.full.page_scroll = 0.0;
                        self.full.todo_sel = None;
                        return true;
                    }
                }
                // Panel tengah: baris tugas tanggal terpilih.
                if cx >= mx0 && cx <= mx0 + mw && cy >= top && cy <= bottom {
                    let sel = self.full.todo_selected;
                    let day: Vec<usize> = self.todos.iter().enumerate()
                        .filter(|(_, t)| t.2 == sel
                            && (self.full.on("todoShowDone") || !t.0))
                        .map(|(i, _)| i).collect();
                    let font = if self.full.todo_cal_min { 16.5 } else { 14.5 };
                    let mut ry = top + 10.0 - self.full.page_scroll;
                    if self.full.todo_adding {
                        if cy >= ry && cy <= ry + 46.0 {
                            self.focus_field("todo");
                            return true;
                        }
                        ry += 46.0;
                    }
                    for &i in &day {
                        let rh = if self.full.todo_edit == Some(i) {
                            46.0
                        } else {
                            self.wrap_height(&self.todos[i].1,
                                             mw - 24.0 - 62.0, font, false) + 16.0
                        };
                        if cy >= ry && cy <= ry + rh {
                            if self.full.todo_edit == Some(i) {
                                self.focus_field("todo");
                                return true;
                            }
                            let rx = mx0 + 12.0;
                            let rw = mw - 24.0;
                            if cx >= rx + rw - 40.0 {
                                if self.full.on("todoConfirmDelete")
                                    && self.full.todo_confirm != Some(i) {
                                    self.full.todo_confirm = Some(i);
                                    self.toast("Delete task?",
                                        "Click × again to confirm.");
                                } else {
                                    self.todos.remove(i);
                                    self.full.todo_sel = None;
                                    self.full.todo_confirm = None;
                                    save_state(self.water_ml, &self.todos);
                                }
                            } else if cx <= rx + 44.0 {
                                self.todos[i].0 = !self.todos[i].0;
                                self.full.todo_sel = Some(i);
                                save_state(self.water_ml, &self.todos);
                            } else {
                                // Klik teks: pilih (Edit Task membuka inline).
                                self.full.todo_sel = Some(i);
                            }
                            return true;
                        }
                        ry += rh;
                    }
                    self.start_list_drag(cx, cy);
                    return true;
                }
                false
            }
            5 => self.ai_click(cx, cy, x, w),
            6 | 7 => false,
            8 => {
                let pad = 26.0;
                let search_w = if self.page_full { 240.0 } else { 150.0 };
                if hit(cx, cy, x + pad, 52.0, search_w, 38.0) {
                    self.focus_field("clip_search");
                    return true;
                }
                let bx = x + pad + search_w + 8.0;
                if hit(cx, cy, bx, 52.0, 96.0, 38.0) {
                    if let Some(t) = clip_get() {
                        if !t.trim().is_empty()
                            && !self.full.clip.iter().any(|(_, c)| *c == t) {
                            self.full.clip.insert(0, (false, t));
                            self.full.clip.truncate(60);
                            self.full.save();
                        }
                    }
                    return true;
                }
                if hit(cx, cy, bx + 104.0, 52.0, 88.0, 38.0) {
                    match clip_get() {
                        Some(t) if !t.is_empty() =>
                            self.toast("Paste test", &truncate(&t.replace('\n', " "), 48)),
                        _ => self.toast("Paste test", "Clipboard is empty."),
                    }
                    return true;
                }
                if hit(cx, cy, bx + 200.0, 52.0, 72.0, 38.0) {
                    // Animasi clear-all: ghost baris vacuum berurutan
                    // ke tombol Clear (pinned tetap, tidak ikut).
                    let list_top = if self.full.on("clipboardCapture") { 122.0 } else { 134.0 };
                    let now = now_tick();
                    let mut idx = 0u64;
                    for (row, (pinned, text)) in self.full.clip.iter().enumerate() {
                        if *pinned {
                            continue;
                        }
                        let gy = list_top - self.full.page_scroll + row as f32 * 46.0;
                        if gy + 40.0 >= list_top && gy <= self.content_bottom() {
                            self.full.ghosts.push((
                                text.replace('\n', " "), x + pad, gy,
                                w - pad * 2.0, 40.0,
                                bx + 236.0, 71.0, now + idx * 60,
                            ));
                            idx += 1;
                        }
                    }
                    self.full.clip.retain(|(p, _)| *p);
                    self.full.save();
                    return true;
                }
                let q = self.full.clip_search.to_lowercase();
                let items: Vec<usize> = self.full.clip.iter().enumerate()
                    .filter(|(_, (_, t))| q.is_empty() || t.to_lowercase().contains(&q))
                    .map(|(i, _)| i).collect();
                let list_top = if self.full.on("clipboardCapture") { 122.0 } else { 134.0 };
                let row = ((cy - list_top + self.full.page_scroll) / 46.0) as i32;
                if cy >= list_top && row >= 0 && (row as usize) < items.len() {
                    let i = items[row as usize];
                    if cx > x + w - pad - 44.0 {
                        self.full.clip.remove(i);
                        self.full.save();
                    } else if cx > x + w - pad - 72.0 {
                        self.full.clip[i].0 = !self.full.clip[i].0;
                        self.full.save();
                    } else {
                        let text = self.full.clip[i].1.clone();
                        self.full.last_clip = text.clone();
                        clip_set(&text);
                        self.toast("Copied", &truncate(&text.replace('\n', " "), 48));
                    }
                    return true;
                }
                self.start_list_drag(cx, cy);
                true
            }
            9 => {
                let pad = 26.0;
                let by = self.content_bottom() - 38.0;
                if hit(cx, cy, x + pad, by, 110.0, 34.0) {
                    self.toast("Screenshot OCR",
                               "Paste a screenshot (Ctrl+V) or drop it here.");
                    return true;
                }
                if hit(cx, cy, x + pad + 118.0, by, 104.0, 34.0) {
                    if !self.full.ocr_text.is_empty() {
                        clip_set(&self.full.ocr_text.clone());
                        self.toast("Copied", "OCR text copied.");
                    }
                    return true;
                }
                if hit(cx, cy, x + pad + 230.0, by, 84.0, 34.0) {
                    self.full.ocr_text.clear();
                    self.full.ocr_status =
                        "Paste an image (Ctrl+V) or drop it here.".into();
                    return true;
                }
                if cy > 52.0 && cy < by {
                    self.focus_field("ocr");
                    return true;
                }
                false
            }
            10 => {
                let presets = [1.0f32, 5.0, 10.0, 15.0, 30.0];
                let mut px = x + w / 2.0 - 196.0;
                for mins in presets {
                    if hit(cx, cy, px, 142.0 + yo, 52.0, 30.0) {
                        self.full.timer_total = mins * 60.0;
                        self.full.timer_left = self.full.timer_total;
                        self.full.timer_running = false;
                        self.clear_toast_action(&ToastAction::Timer(0.0));
                        self.full.save();
                        return true;
                    }
                    px += 60.0;
                }
                if hit(cx, cy, px, 142.0 + yo, 52.0, 30.0) {
                    self.focus_field("timer_custom");
                    return true;
                }
                if hit(cx, cy, x + w / 2.0 - 104.0, 188.0 + yo, 96.0, 36.0) {
                    if self.full.timer_left <= 0.0 {
                        self.full.timer_left = self.full.timer_total;
                    }
                    self.full.timer_running = !self.full.timer_running;
                    self.clear_toast_action(&ToastAction::Timer(0.0));
                    return true;
                }
                if hit(cx, cy, x + w / 2.0 + 8.0, 188.0 + yo, 96.0, 36.0) {
                    self.full.timer_running = false;
                    self.full.timer_left = self.full.timer_total;
                    self.clear_toast_action(&ToastAction::Timer(0.0));
                    return true;
                }
                false
            }
            11 => {
                let pad = 26.0;
                if hit(cx, cy, x + pad, 52.0, w - pad * 2.0 - 188.0, 38.0) {
                    self.focus_field("cal_url");
                    return true;
                }
                if hit(cx, cy, x + w - pad - 180.0, 52.0, 88.0, 38.0) {
                    self.import_calendar();
                    return true;
                }
                if hit(cx, cy, x + w - pad - 88.0, 52.0, 88.0, 38.0) {
                    if let Some(path) = pick_file("ICS files\0*.ics\0All files\0*.*\0") {
                        match std::fs::read_to_string(&path) {
                            Ok(text) => {
                                let events = parse_ics(&text);
                                if events.is_empty() {
                                    self.full.cal_status =
                                        "No events found in that ICS. Check the URL/file and try again.".into();
                                } else {
                                    let n = events.len();
                                    self.full.cal_events = events;
                                    self.full.cal_status = format!(
                                        "Imported {n} events. Stored only on this PC.");
                                    self.full.save();
                                }
                            }
                            Err(_) => {
                                self.full.cal_status = "Could not read that file.".into();
                            }
                        }
                    }
                    return true;
                }
                self.start_list_drag(cx, cy);
                true
            }
            12 => {
                let pad = 26.0;
                let side_w = if self.page_full { 188.0 } else { 148.0 };
                if hit(cx, cy, x + pad, 52.0, 92.0, 34.0) {
                    self.note_snapshot();
                    self.full.notes.insert(0, String::new());
                    self.full.note_idx = 0;
                    self.full.note_caret = 0;
                    self.full.note_anchor = 0;
                    self.full.save();
                    self.focus_field("note");
                    return true;
                }
                if cx < x + pad + side_w && cy >= 94.0 {
                    let row = ((cy - 94.0 + self.full.page_scroll) / 42.0) as i32;
                    if row >= 0 && (row as usize) < self.full.notes.len() {
                        self.full.note_idx = row as usize;
                        let end = self.full.notes[self.full.note_idx].len();
                        self.full.note_caret = end;
                        self.full.note_anchor = end;
                        return true;
                    }
                    self.start_list_drag(cx, cy);
                    return true;
                }
                let ex = x + pad + side_w + 12.0;
                let ew = w - pad * 2.0 - side_w - 12.0;
                let by = self.content_bottom() - 38.0;
                if hit(cx, cy, ex + ew - 206.0, by, 62.0, 34.0) {
                    // Ada seleksi: copy seleksi saja, selain itu semua.
                    let (lo, hi) = self.note_sel_range();
                    let note = self.full.notes.get(self.full.note_idx)
                        .cloned().unwrap_or_default();
                    let text = if hi > lo { note[lo..hi].to_string() } else { note };
                    if !text.is_empty() {
                        clip_set(&text);
                        self.toast("Copied", "Note copied.");
                    }
                    return true;
                }
                if hit(cx, cy, ex + ew - 138.0, by, 62.0, 34.0) {
                    self.note_snapshot();
                    if let Some(n) = self.full.notes.get_mut(self.full.note_idx) {
                        n.clear();
                    }
                    self.full.note_caret = 0;
                    self.full.note_anchor = 0;
                    self.full.save();
                    return true;
                }
                if hit(cx, cy, ex + ew - 70.0, by, 70.0, 34.0) {
                    self.note_snapshot();
                    if self.full.notes.len() > 1 {
                        self.full.notes.remove(self.full.note_idx);
                        self.full.note_idx = self.full.note_idx
                            .min(self.full.notes.len() - 1);
                    } else {
                        self.full.notes[0].clear();
                    }
                    let end = self.full.notes[self.full.note_idx].len();
                    self.full.note_caret = end;
                    self.full.note_anchor = end;
                    self.full.save();
                    return true;
                }
                if cx >= ex && cy >= 52.0 && cy < by {
                    self.focus_field("note");
                    // Klik memindah kursor; tahan+drag = block teks
                    // (anchor di titik tekan, caret ikut mouse).
                    // Shift+klik memperluas seleksi dari anchor lama.
                    let placed = self.note_offset_at(cx, cy);
                    self.full.note_caret = placed;
                    if unsafe { GetAsyncKeyState(0x10) } >= 0 {
                        self.full.note_anchor = placed;
                    }
                    self.drag = Drag::NoteSelect;
                    // Pause animasi: slide halaman dibekukan supaya
                    // teks tidak bergerak di bawah mouse saat block.
                    self.page_t = 1.0;
                    return true;
                }
                false
            }
            13 => {
                let (pad, lang_y, lang_h, src_w, swap_w, box_y, box_h,
                     script_y, actions_y, actions_h, out_y, out_h) =
                    self.tr_geom(self.w);
                let cx0 = x + pad;
                let content_w = self.w - pad * 2.0;
                // Picker modal di atas semua kontrol Translate.
                if self.full.tr_picker != 0 {
                    let (px, py, pw, ph, list_y, list_h) =
                        self.tr_picker_geom(x, w);
                    if hit(cx, cy, px + pw - 46.0, py + 12.0, 34.0, 34.0) {
                        self.tr_close_picker();
                        return true;
                    }
                    if hit(cx, cy, px + 12.0, py + 12.0, pw - 66.0, 34.0) {
                        self.focus_field("tr_search");
                        return true;
                    }
                    // Recent chips
                    let mut rx = px + 12.0 + 54.0;
                    for code in self.full.tr_recent.clone().iter().take(4) {
                        let Some(lang) = crate::translate::language(code)
                            else { continue };
                        if self.full.tr_picker == 2 && lang.code == "auto" {
                            continue;
                        }
                        let cw = (self.measure_text(lang.name, 11.5, true)
                            + 22.0).min(px + pw - 12.0 - rx);
                        if cw < 44.0 { break; }
                        if hit(cx, cy, rx, py + 52.0, cw, 26.0) {
                            self.tr_select_language(lang.code);
                            return true;
                        }
                        rx += cw + 7.0;
                    }
                    if cy >= list_y && cy <= list_y + list_h
                        && cx >= px + 12.0 && cx <= px + pw - 12.0 {
                        let list = self.tr_picker_list();
                        let col_w = (pw - 24.0 - 8.0) / 2.0;
                        let col = if cx >= px + 12.0 + col_w + 8.0 {
                            1usize
                        } else { 0usize };
                        let row = ((cy - list_y
                            + self.full.tr_picker_scroll) / 32.0) as usize;
                        let idx = row * 2 + col;
                        self.full.tr_picker_pending = list.get(idx)
                            .map(|l| l.code.to_string())
                            .unwrap_or_default();
                        if idx < list.len() {
                            self.full.tr_picker_highlight = idx;
                        }
                        self.drag = Drag::TranslatePicker;
                        self.full.drag_start =
                            (cx, cy, self.full.tr_picker_scroll, false);
                        return true;
                    }
                    if hit(cx, cy, px, py, pw, ph) {
                        return true; // modal: klik lain ditelan
                    }
                    self.tr_close_picker();
                    return true;
                }
                // Source / swap / target (kartu From/To opsi B)
                let _ = swap_w;
                let card_w = (content_w - 44.0) / 2.0;
                let swap_cx = cx0 + card_w + 22.0;
                let swap_cy = lang_y + lang_h / 2.0;
                if hit(cx, cy, swap_cx - 22.0, swap_cy - 22.0,
                       44.0, 44.0) {
                    self.tr_swap();
                    return true;
                }
                if hit(cx, cy, cx0, lang_y, card_w, lang_h) {
                    self.tr_open_picker(1);
                    return true;
                }
                if hit(cx, cy, cx0 + card_w + 44.0, lang_y,
                       card_w, lang_h) {
                    self.tr_open_picker(2);
                    return true;
                }
                let (in_x, in_w, out_x, out_w) = if self.page_full {
                    (cx0, src_w, cx0 + content_w - src_w, src_w)
                } else {
                    (cx0, content_w, cx0, content_w)
                };
                if hit(cx, cy, in_x, box_y, in_w, box_h) {
                    self.focus_field("tr_in");
                    return true;
                }
                if hit(cx, cy, out_x, out_y, out_w, out_h) {
                    if !self.full.tr_out.is_empty() {
                        self.focus_field("tr_out");
                    }
                    return true;
                }
                // Segmented script / reading toggle
                if self.tr_has_script_row() || self.page_full {
                    let seg_w = if self.page_full { 340.0 } else { 300.0 };
                    if self.full.tr_to == "ja"
                        && hit(cx, cy, cx0, script_y, seg_w, 28.0) {
                        let idx = (((cx - cx0) / (seg_w / 3.0)) as usize)
                            .min(2);
                        let val = ["mixed", "kana", "romaji"][idx];
                        self.full.val.insert(
                            "trJapaneseScript".into(), val.into());
                        self.full.save();
                        self.full.needs_draw = true;
                        return true;
                    }
                    if (self.full.tr_to == "zh-CN"
                        || self.full.tr_to == "zh-TW")
                        && hit(cx, cy, cx0, script_y, seg_w, 28.0) {
                        let idx = (((cx - cx0) / (seg_w / 2.0)) as usize)
                            .min(1);
                        self.full.tr_to =
                            ["zh-CN", "zh-TW"][idx].into();
                        crate::translate::push_recent(
                            &mut self.full.tr_recent,
                            &self.full.tr_to.clone());
                        self.full.save();
                        self.full.needs_draw = true;
                        return true;
                    }
                    if self.page_full
                        && hit(cx, cy, cx0 + content_w - 142.0,
                               script_y, 142.0, 28.0) {
                        let on = self.full.on("trReading");
                        self.full.set.insert("trReading".into(), !on);
                        self.full.save();
                        self.full.needs_draw = true;
                        return true;
                    }
                }
                // Baris aksi
                if self.page_full {
                    let widths = [112.0, 112.0, 92.0, 104.0, 92.0, 71.0];
                    let mut bx = cx0;
                    for (i, bw) in widths.iter().enumerate() {
                        if hit(cx, cy, bx, actions_y, *bw, actions_h) {
                            match i {
                                0 => self.do_translate(),
                                1 => {
                                    if let Some(t) = clip_get() {
                                        self.full.tr_in = t;
                                        self.full.tr_in_reading.clear();
                                        self.full.tr_detected.clear();
                                        self.full.tr_in_scroll = 0.0;
                                        self.focus_field("tr_in");
                                    }
                                }
                                2 => self.tr_copy(0),
                                3 => self.tr_copy(1),
                                4 => self.tr_copy(2),
                                _ => self.tr_clear(),
                            }
                            return true;
                        }
                        bx += bw + 9.0;
                    }
                } else {
                    let widths = [78.0, 58.0, 52.0, 88.0, 50.0, 52.0, 40.0];
                    let mut bx = cx0;
                    for (i, bw) in widths.iter().enumerate() {
                        if hit(cx, cy, bx, actions_y, *bw, actions_h) {
                            match i {
                                0 => self.do_translate(),
                                1 => {
                                    if let Some(t) = clip_get() {
                                        self.full.tr_in = t;
                                        self.full.tr_in_reading.clear();
                                        self.full.tr_detected.clear();
                                        self.full.tr_in_scroll = 0.0;
                                        self.focus_field("tr_in");
                                    }
                                }
                                2 => self.tr_copy(0),
                                3 => self.tr_copy(1),
                                4 => self.tr_copy(2),
                                5 => self.tr_clear(),
                                _ => {
                                    let on = self.full.on("trReading");
                                    self.full.set.insert(
                                        "trReading".into(), !on);
                                    self.full.save();
                                    self.toast("Reading",
                                        if on { "Reading line hidden." }
                                        else { "Reading line shown for non-Latin scripts." });
                                }
                            }
                            return true;
                        }
                        bx += bw + 6.0;
                    }
                }
                false
            }
            14 => {
                let pad = 34.0;
                let left_w = (w - pad * 2.0 - 12.0) * 0.535;
                let ch = self.content_bottom() - 52.0;
                if hit(cx, cy, x + pad + 16.0, 52.0 + ch - 46.0, left_w - 32.0, 34.0)
                    || (cx < x + pad + left_w && cy > 94.0 && cy < 52.0 + ch - 52.0
                        && !self.history.is_empty()) {
                    self.goto(15);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn start_list_drag(&mut self, cx: f32, cy: f32) {
        self.drag = Drag::ListScroll;
        let start = if self.page == 3 {
            self.full.shelf_scroll
        } else {
            self.full.page_scroll
        };
        self.full.drag_start = (cx, cy, start, false);
    }
    pub fn pomo_total(&self) -> f32 {
        if self.pomo_focus && self.full.pomo_extra_focus {
            5.0 * 60.0 // snooze fokus ekstra
        } else if self.pomo_focus {
            self.full.value("pomoFocus").parse::<f32>().unwrap_or(25.0) * 60.0
        } else {
            self.full.value("pomoBreak").parse::<f32>().unwrap_or(5.0) * 60.0
        }
    }
    fn add_todo(&mut self) {
        // Enter inline: Add = unshift tanggal terpilih;
        // Edit = ganti teks (done/tanggal tetap). Esc batal.
        let task = self.full.todo_input.trim().to_string();
        if task.is_empty() {
            return;
        }
        self.todo_ensure();
        if let Some(i) = self.full.todo_edit.take() {
            if i < self.todos.len() {
                self.todos[i].1 = task;
                self.full.todo_sel = Some(i);
            }
        } else {
            let date = self.full.todo_selected;
            self.todos.insert(0, (false, task, date));
            self.full.todo_sel = Some(0);
        }
        self.full.todo_adding = false;
        self.full.todo_input.clear();
        self.full.focus = "";
        save_state(self.water_ml, &self.todos);
    }
    /* Back Ask AI (preview aiGoBack): balik ke halaman asal,
       atau tutup pill bila tidak ada halaman asal. */
    pub fn ai_go_back(&mut self) {
        self.full.focus = "";
        self.full.ai_chat = false;
        if let Some(target) = self.ai_return_page.take() {
            if target != 5 {
                self.goto(target);
                return;
            }
        }
        self.pinned = false;
        self.expanded = false;
    }
    fn ai_translate_action(&mut self) {
        let source = if !self.full.ai_input.trim().is_empty() {
            self.full.ai_input.trim().to_string()
        } else {
            self.full.ai_msgs.iter().rev().find(|(u, _)| !u)
                .map(|(_, m)| m.clone()).unwrap_or_default()
        };
        if source.is_empty() || self.full.ai_busy || self.full.tr_busy {
            self.toast("Translate", "Type text to translate…");
            self.focus_field("ai");
            return;
        }
        self.full.ai_chat = true;
        self.full.ai_input.clear();
        self.full.ai_msgs.push((true, source.clone()));
        self.full.tr_in = source;
        self.full.ai_tr_pending = true;
        self.full.ai_busy = true;
        self.full.page_scroll = f32::MAX / 2.0;
        self.do_translate();
    }
    fn ai_search_action(&mut self) {
        let q = self.full.ai_input.trim().to_string();
        if q.is_empty() {
            self.toast("Search", "Type a search query…");
            self.focus_field("ai");
            return;
        }
        open_path(&format!("https://www.google.com/search?q={}",
                           url_encode(&q)));
    }
    fn ai_click(&mut self, cx: f32, cy: f32, x: f32, w: f32) -> bool {
        if !self.full.ai_chat {
            if (cx - (x + 31.0)).hypot(cy - 39.0) <= 20.0
                || (cx - (x + 74.0)).hypot(cy - 39.0) <= 20.0 {
                self.ai_go_back();
                return true;
            }
            if (cx - (x + 109.0)).hypot(cy - 39.0) <= 17.0 {
                self.attach_ai();
                return true;
            }
            if hit(cx, cy, x + 130.0, 19.0, w - 330.0, 40.0) {
                self.focus_field("ai");
                return true;
            }
            if hit(cx, cy, x + w - 196.0, 21.0, 36.0, 36.0) {
                self.ai_translate_action();
                return true;
            }
            if hit(cx, cy, x + w - 152.0, 21.0, 36.0, 36.0) {
                self.ai_search_action();
                return true;
            }
            if hit(cx, cy, x + w - 108.0, 21.0, 36.0, 36.0) {
                self.full.ai_chat = true;
                self.page_full = false;
                return true;
            }
            if (cx - (x + w - 42.0)).hypot(cy - 39.0) <= 22.0 {
                self.send_ai();
                return true;
            }
            return false;
        }
        let g = self.ai_geom(x, w);
        let hitr = |r: (f32, f32, f32, f32)| hit(cx, cy, r.0, r.1, r.2, r.3);
        if hitr(g[0]) || (cx - (x + 96.0)).hypot(cy - 34.0) <= 20.0 {
            self.ai_go_back();
            return true;
        }
        // Ikon header saja di sini; ikon form (g[10..12]) dicek
        // setelah sheet chooser: sheet modal menutupi form, dan
        // tombol Save sheet (y286) tumpang tindih ikon search/
        // expand form (form_y=h-88) — klik Save dulu kena expand
        // sehingga chat collapse ke pill lalu hilang ke atas.
        if hitr(g[1]) {
            // Expand di chat = collapse ke pill.
            self.full.ai_chat = false;
            self.hover_hold_w = 720.0;
            self.hover_hold_h = FULL_H;
            return true;
        }
        if hitr(g[2]) {
            self.ai_translate_action();
            return true;
        }
        if hitr(g[3]) {
            self.ai_search_action();
            return true;
        }
        if hit(cx, cy, g[1].0 - 44.0, 16.0, 36.0, 36.0) {
            self.pinned = !self.pinned;
            return true;
        }
        if self.full.ai_key_open {
            let sx = x + 34.0;
            let sw = w - 68.0;
            if hit(cx, cy, x + w - 58.0, 60.0, 28.0, 28.0) {
                self.full.ai_key_open = false;
                self.full.save();
                self.focus_field("ai");
                return true;
            }
            let pw = (sw - 24.0) / 4.0;
            for i in 0..4 {
                if hit(cx, cy, sx + i as f32 * (pw + 8.0), 86.0, pw, 34.0) {
                    if self.full.ai_provider != i {
                        self.full.ai_provider = i;
                        self.full.ai_model = DEFAULT_MODELS[i].into();
                    }
                    self.full.save();
                    return true;
                }
            }
            if hit(cx, cy, sx + sw - 240.0, 124.0, 240.0, 26.0) {
                self.focus_field("ai_model");
                return true;
            }
            for (i, m) in MODELS[self.full.ai_provider].iter().enumerate() {
                if hit(cx, cy, sx, 156.0 + i as f32 * 36.0, sw, 30.0) {
                    self.full.ai_model = m.to_string();
                    self.full.save();
                    return true;
                }
            }
            if hit(cx, cy, sx, 286.0, sw - 104.0, 36.0) {
                self.focus_field("ai_key");
                return true;
            }
            if hit(cx, cy, sx + sw - 92.0, 286.0, 92.0, 36.0) {
                self.full.save();
                self.full.ai_key_open = false;
                self.focus_field("ai");
                return true;
            }
            return true; // sheet modal: klik lain ditelan
        }
        // Ikon form translate/search/expand (setelah sheet).
        if hitr(g[10]) {
            self.ai_translate_action();
            return true;
        }
        if hitr(g[11]) {
            self.ai_search_action();
            return true;
        }
        if hitr(g[12]) {
            self.full.ai_chat = false;
            self.hover_hold_w = 720.0;
            self.hover_hold_h = FULL_H;
            return true;
        }
        if hitr(g[4]) || hitr(g[5]) || hitr(g[6]) {
            self.full.ai_key_open = true;
            return true;
        }
        if hitr(g[7]) {
            // Clear: kosongkan chat, tetap di chat (beda New
            // chat). Tray lampiran tidak ikut terhapus.
            if self.full.ai_busy {
                self.toast("Ask AI is sending",
                           "Wait for the reply first.");
                return true;
            }
            self.full.ai_msgs.clear();
            self.full.ai_failed_bubble = None;
            self.full.page_scroll = 0.0;
            return true;
        }
        // Tray multi-lampiran: x hapus satu chip, badan chip
        // error menjelaskan masalahnya. Terkunci saat kirim.
        if !self.full.ai_attach.is_empty() {
            let rects = self.ai_tray_rects(x, w);
            for (id, chip, close) in rects {
                if hitr(close) {
                    if self.full.ai_busy {
                        self.toast("Ask AI is sending",
                                   "Attachments unlock after the reply.");
                    } else {
                        self.remove_attachment(id);
                    }
                    return true;
                }
                if hitr(chip) {
                    if let Some(att) = self.full.ai_attach.iter()
                        .find(|a| a.id == id).cloned() {
                        if let Some(err) = self.attachment_error(&att) {
                            self.toast(&att.name, &err);
                        } else {
                            self.toast(&att.name, &format!(
                                "{} · {} · ready to send",
                                att.kind.label(),
                                crate::attachments::format_size(att.size)));
                        }
                    }
                    return true;
                }
            }
        }
        if hitr(g[8]) {
            self.attach_ai();
            return true;
        }
        if hitr(g[9]) {
            self.focus_field("ai");
            return true;
        }
        if hitr(g[13]) {
            self.send_ai();
            return true;
        }
        // Footer Copy / New chat.
        let foot_y = self.h - 40.0;
        if hit(cx, cy, x + w - 34.0 - 176.0, foot_y, 72.0, 30.0) {
            if let Some((_, text)) = self.full.ai_msgs.iter().rev()
                .find(|(u, _)| !u) {
                clip_set(&text.clone());
                self.full.ai_copied_until = now_tick() + 1600;
                self.full.needs_draw = true;
            }
            return true;
        }
        if hit(cx, cy, x + w - 34.0 - 96.0, foot_y, 96.0, 30.0) {
            if self.full.ai_busy {
                self.toast("Ask AI is sending",
                           "Wait for the reply first.");
                return true;
            }
            // New chat: bersih total + balik pill.
            self.full.ai_msgs.clear();
            self.full.ai_input.clear();
            self.full.ai_attach.clear();
            self.full.ai_attach_scroll = 0.0;
            self.full.ai_failed_bubble = None;
            self.attach_bmps.clear();
            self.full.ai_chat = false;
            self.full.page_scroll = 0.0;
            self.hover_hold_w = 720.0;
            self.hover_hold_h = FULL_H;
            self.focus_field("ai");
            return true;
        }
        self.start_list_drag(cx, cy);
        true
    }


    /* ---- Editor Quick Notes: caret + seleksi + undo (notepad) ---- */
    fn note_text(&self) -> String {
        self.full.notes.get(self.full.note_idx).cloned().unwrap_or_default()
    }
    fn note_clamp(&self, mut off: usize) -> usize {
        let t = self.note_text();
        off = off.min(t.len());
        while off > 0 && !t.is_char_boundary(off) { off -= 1; }
        off
    }
    fn note_sel_range(&self) -> (usize, usize) {
        let a = self.note_clamp(self.full.note_anchor);
        let c = self.note_clamp(self.full.note_caret);
        (a.min(c), a.max(c))
    }
    fn note_snapshot(&mut self) {
        self.full.note_undo.push((self.full.notes.clone(),
            self.full.note_idx, self.full.note_caret, self.full.note_anchor));
        if self.full.note_undo.len() > 100 { self.full.note_undo.remove(0); }
        self.full.note_redo.clear();
        self.full.note_typing_at = 0;
    }
    fn note_restore(&mut self, st: (Vec<String>, usize, usize, usize)) {
        self.full.notes = st.0;
        if self.full.notes.is_empty() { self.full.notes.push(String::new()); }
        self.full.note_idx = st.1.min(self.full.notes.len() - 1);
        self.full.note_caret = self.note_clamp(st.2);
        self.full.note_anchor = self.note_clamp(st.3);
        self.full.note_typing_at = 0;
        self.full.save();
    }
    fn note_undo(&mut self) {
        if let Some(st) = self.full.note_undo.pop() {
            self.full.note_redo.push((self.full.notes.clone(),
                self.full.note_idx, self.full.note_caret, self.full.note_anchor));
            self.note_restore(st);
        }
    }
    fn note_redo(&mut self) {
        if let Some(st) = self.full.note_redo.pop() {
            self.full.note_undo.push((self.full.notes.clone(),
                self.full.note_idx, self.full.note_caret, self.full.note_anchor));
            self.note_restore(st);
        }
    }
    // Ganti seleksi dengan teks (ketik/paste/Enter/Tab).
    // typing=true: ketik beruntun <1,2 dtk jadi satu langkah undo.
    fn note_insert(&mut self, text: &str, typing: bool) {
        let now = now_tick();
        let coalesce = typing && self.full.note_typing_at > 0
            && now.saturating_sub(self.full.note_typing_at) < 1200
            && self.full.note_anchor == self.full.note_caret;
        if !coalesce { self.note_snapshot(); }
        self.full.note_typing_at = if typing { now } else { 0 };
        let (lo, hi) = self.note_sel_range();
        let i = self.full.note_idx;
        if let Some(n) = self.full.notes.get_mut(i) {
            n.replace_range(lo..hi, text);
        }
        self.full.note_caret = lo + text.len();
        self.full.note_anchor = self.full.note_caret;
        self.full.save();
    }
    fn note_delete(&mut self, forward: bool, word: bool) {
        let (lo, hi) = self.note_sel_range();
        let t = self.note_text();
        let (a, b) = if hi > lo {
            (lo, hi)
        } else if forward {
            let end = if word { Self::word_fwd(&t, lo) }
                else { t[lo..].chars().next().map(|c| lo + c.len_utf8()).unwrap_or(lo) };
            (lo, end)
        } else {
            let start = if word { Self::word_back(&t, lo) }
                else { t[..lo].chars().next_back().map(|c| lo - c.len_utf8()).unwrap_or(lo) };
            (start, lo)
        };
        if b <= a { return; }
        self.note_snapshot();
        let i = self.full.note_idx;
        if let Some(n) = self.full.notes.get_mut(i) { n.replace_range(a..b, ""); }
        self.full.note_caret = a;
        self.full.note_anchor = a;
        self.full.save();
    }
    fn word_back(t: &str, mut off: usize) -> usize {
        let b = t.as_bytes();
        while off > 0 && (b[off - 1] as char).is_whitespace() { off -= 1; }
        while off > 0 && !(b[off - 1] as char).is_whitespace() { off -= 1; }
        while off > 0 && !t.is_char_boundary(off) { off -= 1; }
        off
    }
    fn word_fwd(t: &str, mut off: usize) -> usize {
        let b = t.as_bytes();
        while off < b.len() && (b[off] as char).is_whitespace() { off += 1; }
        while off < b.len() && !(b[off] as char).is_whitespace() { off += 1; }
        while off < b.len() && !t.is_char_boundary(off) { off += 1; }
        off
    }
    fn note_move(&mut self, to: usize, extend: bool) {
        self.full.note_caret = self.note_clamp(to);
        if !extend { self.full.note_anchor = self.full.note_caret; }
        self.full.note_typing_at = 0;
    }
    // Panah atas/bawah: baris logis, kolom karakter dipertahankan.
    fn note_move_line(&mut self, dir: i32, extend: bool) {
        let t = self.note_text();
        let caret = self.note_clamp(self.full.note_caret);
        let line_start = t[..caret].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let col = t[line_start..caret].chars().count();
        let target = if dir < 0 {
            if line_start == 0 { return; }
            let prev_end = line_start - 1;
            let prev_start = t[..prev_end].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let prev = &t[prev_start..prev_end];
            prev_start + prev.char_indices().nth(col)
                .map(|(i, _)| i).unwrap_or(prev.len())
        } else {
            let Some(nl) = t[caret..].find('\n') else { return };
            let next_start = caret + nl + 1;
            let next_end = t[next_start..].find('\n')
                .map(|i| next_start + i).unwrap_or(t.len());
            let next = &t[next_start..next_end];
            next_start + next.char_indices().nth(col)
                .map(|(i, _)| i).unwrap_or(next.len())
        };
        self.note_move(target, extend);
    }
    fn note_key(&mut self, vk: usize, ctrl: bool, shift: bool) -> bool {
        let t = self.note_text();
        let caret = self.note_clamp(self.full.note_caret);
        let (lo, hi) = self.note_sel_range();
        if ctrl {
            match vk {
                0x41 => { // Ctrl+A
                    self.full.note_anchor = 0;
                    self.full.note_caret = t.len();
                }
                0x43 => { // Ctrl+C (seleksi saja, seperti notepad)
                    if hi > lo { clip_set(&t[lo..hi]); }
                }
                0x58 => { // Ctrl+X
                    if hi > lo {
                        clip_set(&t[lo..hi]);
                        self.note_delete(false, false);
                    }
                }
                0x56 => { // Ctrl+V, satu langkah undo
                    if let Some(txt) = clip_get() {
                        let clean: String = txt.replace("\r\n", "\n")
                            .replace('\r', "\n").chars()
                            .filter(|c| *c == '\n' || (*c as u32) >= 32)
                            .take(20000).collect();
                        if !clean.is_empty() { self.note_insert(&clean, false); }
                    }
                }
                0x5A if shift => self.note_redo(), // Ctrl+Shift+Z
                0x5A => self.note_undo(),          // Ctrl+Z
                0x59 => self.note_redo(),          // Ctrl+Y
                0x25 => self.note_move(Self::word_back(&t, caret), shift),
                0x27 => self.note_move(Self::word_fwd(&t, caret), shift),
                0x24 => self.note_move(0, shift),       // Ctrl+Home
                0x23 => self.note_move(t.len(), shift), // Ctrl+End
                0x08 => self.note_delete(false, true),  // Ctrl+Backspace
                0x2E => self.note_delete(true, true),   // Ctrl+Delete
                _ => return false,
            }
            self.full.needs_draw = true;
            return true;
        }
        match vk {
            0x25 => { // Left: seleksi tanpa shift runtuh ke kiri
                let to = if !shift && hi > lo { lo }
                    else { t[..caret].chars().next_back()
                        .map(|c| caret - c.len_utf8()).unwrap_or(0) };
                self.note_move(to, shift);
            }
            0x27 => {
                let to = if !shift && hi > lo { hi }
                    else { t[caret..].chars().next()
                        .map(|c| caret + c.len_utf8()).unwrap_or(t.len()) };
                self.note_move(to, shift);
            }
            0x26 => self.note_move_line(-1, shift),
            0x28 => self.note_move_line(1, shift),
            0x24 => { // Home awal baris
                let ls = t[..caret].rfind('\n').map(|i| i + 1).unwrap_or(0);
                self.note_move(ls, shift);
            }
            0x23 => { // End akhir baris
                let le = t[caret..].find('\n').map(|i| caret + i).unwrap_or(t.len());
                self.note_move(le, shift);
            }
            0x08 => self.note_delete(false, false),
            0x2E => self.note_delete(true, false),
            0x0D => self.note_insert("\n", false),
            0x09 => self.note_insert("    ", true),
            _ => return false,
        }
        self.full.needs_draw = true;
        true
    }

    fn tr_search_insert(&mut self, text: &str) {
        let caret = self.full.tr_search_caret.min(self.full.tr_search.len());
        let anchor = self.full.tr_search_anchor.min(self.full.tr_search.len());
        let (lo, hi) = (anchor.min(caret), anchor.max(caret));
        self.full.tr_search.replace_range(lo..hi, text);
        self.full.tr_search_caret = lo + text.len();
        self.full.tr_search_anchor = self.full.tr_search_caret;
        self.full.tr_picker_scroll = 0.0;
        self.full.tr_picker_highlight = 0;
    }
    fn tr_search_delete(&mut self, forward: bool) {
        let t = self.full.tr_search.clone();
        let caret = self.full.tr_search_caret.min(t.len());
        let anchor = self.full.tr_search_anchor.min(t.len());
        let (lo, hi) = (anchor.min(caret), anchor.max(caret));
        let (a, b) = if hi > lo {
            (lo, hi)
        } else if forward {
            (lo, t[lo..].chars().next()
                .map(|c| lo + c.len_utf8()).unwrap_or(lo))
        } else {
            (t[..lo].chars().next_back()
                .map(|c| lo - c.len_utf8()).unwrap_or(lo), lo)
        };
        if b > a {
            self.full.tr_search.replace_range(a..b, "");
            self.full.tr_search_caret = a;
            self.full.tr_search_anchor = a;
            self.full.tr_picker_scroll = 0.0;
            self.full.tr_picker_highlight = 0;
        }
    }
    fn tr_picker_move(&mut self, delta: i32) {
        let list = self.tr_picker_list();
        if list.is_empty() { return; }
        let cur = self.full.tr_picker_highlight.min(list.len() - 1) as i32;
        let next = (cur + delta).clamp(0, list.len() as i32 - 1) as usize;
        self.full.tr_picker_highlight = next;
        let row_y = (next / 2) as f32 * 32.0;
        let (_, _, _, _, _, list_h) = self.tr_picker_geom(0.0, self.w);
        if row_y < self.full.tr_picker_scroll {
            self.full.tr_picker_scroll = row_y;
        } else if row_y + 32.0 > self.full.tr_picker_scroll + list_h {
            self.full.tr_picker_scroll = row_y + 32.0 - list_h;
        }
        let max = self.tr_picker_max_scroll(self.w);
        self.full.tr_picker_scroll =
            self.full.tr_picker_scroll.clamp(0.0, max);
    }

    /* Keyboard: WM_CHAR + WM_KEYDOWN saat field fokus. */
    pub fn full_char(&mut self, code: u32) {
        if self.full.focus.is_empty() || code < 32 {
            return;
        }
        let Some(ch) = char::from_u32(code) else { return };
        match self.full.focus {
            "todo" => self.full.todo_input.push(ch),
            "ai" => self.full.ai_input.push(ch),
            "ai_model" => self.full.ai_model.push(ch),
            "ai_key" => self.full.ai_key.push(ch),
            "clip_search" => self.full.clip_search.push(ch),
            "cal_url" => self.full.cal_url.push(ch),
            "timer_custom" => {
                if ch.is_ascii_digit() && self.full.timer_custom.len() < 3 {
                    self.full.timer_custom.push(ch);
                }
            }
            "note" => {
                let mut buf = [0u8; 4];
                self.note_insert(ch.encode_utf8(&mut buf), true);
            }
            "tr_in" => {
                self.full.tr_in.push(ch);
                self.full.tr_in_reading.clear();
                self.full.tr_detected.clear();
            }
            "tr_out" => {
                self.full.tr_out.push(ch);
                if !self.full.tr_out_reading.is_empty() {
                    self.full.tr_reading_stale = true;
                }
            }
            "tr_search" => self.tr_search_insert(&ch.to_string()),
            "ocr" => self.full.ocr_text.push(ch),
            _ => {}
        }
        self.full.needs_draw = true;
    }
    pub fn full_key(&mut self, vk: usize) {
        let ctrl = unsafe { GetAsyncKeyState(0x11) } < 0;
        let shift = unsafe { GetAsyncKeyState(0x10) } < 0;
        // Quick Notes: shortcut edit notepad penuh.
        if self.full.focus == "note" && self.note_key(vk, ctrl, shift) {
            return;
        }
        // Picker bahasa: navigasi + edit search penuh.
        if self.page == 13 && self.full.tr_picker != 0 {
            let t = self.full.tr_search.clone();
            let caret = self.full.tr_search_caret.min(t.len());
            let anchor = self.full.tr_search_anchor.min(t.len());
            let (lo, hi) = (anchor.min(caret), anchor.max(caret));
            let handled = if ctrl {
                match vk {
                    0x41 => { // Ctrl+A
                        self.full.tr_search_anchor = 0;
                        self.full.tr_search_caret = t.len();
                        true
                    }
                    0x43 => { // Ctrl+C
                        if hi > lo { clip_set(&t[lo..hi]); }
                        true
                    }
                    0x58 => { // Ctrl+X
                        if hi > lo {
                            clip_set(&t[lo..hi]);
                            self.tr_search_delete(false);
                        }
                        true
                    }
                    0x56 => { // Ctrl+V (satu baris)
                        if let Some(txt) = clip_get() {
                            let clean: String = txt.chars()
                                .filter(|c| (*c as u32) >= 32)
                                .take(80).collect();
                            if !clean.is_empty() {
                                self.tr_search_insert(&clean);
                            }
                        }
                        true
                    }
                    _ => false,
                }
            } else {
                match vk {
                    0x1B => { self.tr_close_picker(); true }
                    0x08 => { self.tr_search_delete(false); true }
                    0x2E => { self.tr_search_delete(true); true }
                    0x25 => {
                        let to = if !shift && hi > lo { lo }
                            else { t[..caret].chars().next_back()
                                .map(|c| caret - c.len_utf8())
                                .unwrap_or(0) };
                        self.full.tr_search_caret = to;
                        if !shift { self.full.tr_search_anchor = to; }
                        true
                    }
                    0x27 => {
                        let to = if !shift && hi > lo { hi }
                            else { t[caret..].chars().next()
                                .map(|c| caret + c.len_utf8())
                                .unwrap_or(t.len()) };
                        self.full.tr_search_caret = to;
                        if !shift { self.full.tr_search_anchor = to; }
                        true
                    }
                    0x24 => {
                        self.full.tr_search_caret = 0;
                        if !shift { self.full.tr_search_anchor = 0; }
                        true
                    }
                    0x23 => {
                        self.full.tr_search_caret = t.len();
                        if !shift { self.full.tr_search_anchor = t.len(); }
                        true
                    }
                    0x26 => { self.tr_picker_move(-2); true }
                    0x28 => { self.tr_picker_move(2); true }
                    0x21 => { self.tr_picker_move(-8); true }
                    0x22 => { self.tr_picker_move(8); true }
                    0x0D => {
                        let list = self.tr_picker_list();
                        if let Some(lang) = list.get(
                            self.full.tr_picker_highlight.min(
                                list.len().saturating_sub(1))) {
                            let code = lang.code.to_string();
                            self.tr_select_language(&code);
                        }
                        true
                    }
                    _ => false,
                }
            };
            if handled {
                self.full.needs_draw = true;
                return;
            }
        }
        // Ctrl+A/C/X untuk kotak Translate (tanpa model seleksi
        // per karakter: salin/potong seluruh isi kotak fokus).
        if ctrl && matches!(self.full.focus, "tr_in" | "tr_out") {
            match vk {
                0x41 | 0x43 => {
                    let text = if self.full.focus == "tr_in" {
                        self.full.tr_in.clone()
                    } else { self.tr_display_out() };
                    if !text.is_empty() { clip_set(&text); }
                    self.full.needs_draw = true;
                    return;
                }
                0x58 => {
                    let text = if self.full.focus == "tr_in" {
                        std::mem::take(&mut self.full.tr_in)
                    } else { std::mem::take(&mut self.full.tr_out) };
                    if !text.is_empty() { clip_set(&text); }
                    if self.full.focus == "tr_out"
                        && !self.full.tr_out_reading.is_empty() {
                        self.full.tr_reading_stale = true;
                    }
                    self.full.needs_draw = true;
                    return;
                }
                _ => {}
            }
        }
        // Ctrl+V: OCR page = OCR; Ask AI input = file/gambar
        // clipboard jadi lampiran, teks jadi teks (newline
        // jadi spasi supaya paste tidak mengirim di tengah);
        // field lain seperti lama.
        if ctrl && vk == 0x56 {
            if self.page == 9 && self.full.focus != "ai" {
                self.ocr_paste();
            } else if self.page == 5 && self.full.focus == "ai"
                && self.paste_ai_clipboard() {
                // tertangani sebagai lampiran
            } else if let Some(t) = clip_get() {
                for ch in t.chars().take(4000) {
                    if ch == '\n' || ch == '\r' {
                        if self.full.focus == "ai" {
                            self.full_char(' ' as u32);
                        } else if ch == '\n'
                            && self.full.focus == "tr_in" {
                            // Paste multi-baris tidak boleh
                            // memicu Enter=Translate di tengah.
                            self.full.tr_in.push('\n');
                            self.full.tr_in_reading.clear();
                            self.full.tr_detected.clear();
                        } else if ch == '\n'
                            && self.full.focus == "tr_out" {
                            self.full.tr_out.push('\n');
                            if !self.full.tr_out_reading.is_empty() {
                                self.full.tr_reading_stale = true;
                            }
                        } else if ch == '\n' {
                            self.full_key(0x0D);
                        }
                    } else if (ch as u32) >= 32 {
                        self.full_char(ch as u32);
                    }
                }
            }
            self.full.needs_draw = true;
            return;
        }
        match vk {
            0x08 => {
                // Backspace
                match self.full.focus {
                    "todo" => { self.full.todo_input.pop(); }
                    "ai" => { self.full.ai_input.pop(); }
                    "ai_model" => { self.full.ai_model.pop(); }
                    "ai_key" => { self.full.ai_key.pop(); }
                    "clip_search" => { self.full.clip_search.pop(); }
                    "cal_url" => { self.full.cal_url.pop(); }
                    "timer_custom" => { self.full.timer_custom.pop(); }
                    "note" => {
                        let i = self.full.note_idx;
                        if let Some(n) = self.full.notes.get_mut(i) { n.pop(); }
                    }
                    "tr_in" => {
                        self.full.tr_in.pop();
                        self.full.tr_in_reading.clear();
                        self.full.tr_detected.clear();
                    }
                    "tr_out" => {
                        self.full.tr_out.pop();
                        if !self.full.tr_out_reading.is_empty() {
                            self.full.tr_reading_stale = true;
                        }
                    }
                    "ocr" => { self.full.ocr_text.pop(); }
                    _ => {}
                }
            }
            0x0D => {
                // Enter
                match self.full.focus {
                    "todo" => self.add_todo(),
                    "ai" => self.send_ai(),
                    "cal_url" => self.import_calendar(),
                    "timer_custom" => {
                        if let Ok(mins) = self.full.timer_custom.parse::<f32>() {
                            if (1.0..=600.0).contains(&mins) {
                                self.full.timer_total = mins * 60.0;
                                self.full.timer_left = self.full.timer_total;
                                self.full.timer_running = false;
                                self.full.save();
                            }
                        }
                        self.full.timer_custom.clear();
                        self.full.focus = "";
                    }
                    "note" => {
                        let i = self.full.note_idx;
                        if let Some(n) = self.full.notes.get_mut(i) {
                            n.push('\n');
                        }
                        self.full.save();
                    }
                    "tr_in" => {
                        // Enter = Translate; Shift+Enter = baris
                        // baru; kosong = tidak apa-apa. Ctrl+Enter
                        // ikut Translate (shift tetap newline).
                        match crate::translate::enter_action(
                            "tr_in", false, shift,
                            !self.full.tr_in.trim().is_empty()) {
                            crate::translate::EnterAction::Translate =>
                                self.do_translate(),
                            crate::translate::EnterAction::Newline => {
                                self.full.tr_in.push('\n');
                                self.full.tr_in_reading.clear();
                                self.full.tr_detected.clear();
                            }
                            _ => {}
                        }
                    }
                    "tr_out" => {
                        self.full.tr_out.push('\n');
                        if !self.full.tr_out_reading.is_empty() {
                            self.full.tr_reading_stale = true;
                        }
                    }
                    "ocr" => self.full.ocr_text.push('\n'),
                    "ai_model" | "ai_key" => {
                        self.full.save();
                        self.full.focus = "";
                    }
                    _ => {}
                }
            }
            0x1B => {
                if self.full.focus == "todo" {
                    self.full.todo_adding = false;
                    self.full.todo_edit = None;
                    self.full.todo_input.clear();
                    self.full.focus = "";
                } else if self.full.all_open {
                    self.full.all_open = false;
                } else {
                    self.full.focus = "";
                    self.full.save();
                }
            }
            _ => {}
        }
        self.full.needs_draw = true;
    }

    pub fn full_drop(&mut self, hdrop: usize) {
        use windows::Win32::UI::Shell::*;
        let mut paths: Vec<String> = Vec::new();
        unsafe {
            let hd = HDROP(hdrop as *mut std::ffi::c_void);
            // OLE IDropTarget aktif = jalur utama; WM_DROPFILES
            // yang ikut masuk tidak boleh menambah dua kali.
            if self.drop_target.is_some() {
                DragFinish(hd);
                return;
            }
            let count = DragQueryFileW(hd, 0xFFFFFFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hd, i, None);
                let mut buf = vec![0u16; (len + 1) as usize];
                let got = DragQueryFileW(hd, i, Some(&mut buf));
                if got > 0 {
                    paths.push(String::from_utf16_lossy(&buf[..got as usize]));
                }
            }
            DragFinish(hd);
        }
        self.full.shelf_drag_over = false;
        self.full.drop_route = 0;
        self.full.drop_count = 0;
        if paths.is_empty() {
            self.toast("Could not add files",
                       "No files were received. Originals unchanged.");
            return;
        }
        let route = if self.expanded && self.page == 5
            && !self.full.all_open {
            2
        } else if self.expanded && self.page == 9
            && !self.full.all_open {
            3
        } else {
            1
        };
        self.expanded = true;
        self.drop_paths_route(paths, route);
        self.full.needs_draw = true;
    }
}

pub fn open_path(path: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    unsafe {
        let p: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = ShellExecuteW(None, w!("open"), PCWSTR(p.as_ptr()),
                              None, None, SW_SHOWNORMAL);
    }
}

/* ================= data + jaringan ================= */

impl State {
    pub fn ensure_data(&mut self) {
        let now = now_tick();
        if (self.page == 6 || self.page == 14)
            && !self.full.weather_loading
            && (self.full.weather.is_none() || now - self.full.weather_at > 900_000) {
            self.full.weather_at = now;
            self.full.weather_loading = true;
            if self.full.weather.is_none() {
                self.full.weather_state = "Loading…";
            }
            let tx = self.full.weather_tx.clone();
            std::thread::spawn(move || {
                // Retry sampai 3x (jeda 1,2 dtk): fetch pertama
                // gagal sesaat tidak lagi mengunci "Could not load".
                let mut out = None;
                for attempt in 0..3 {
                    if attempt > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(1200));
                    }
                    let json = https_get("api.open-meteo.com",
                        "/v1/forecast?latitude=-5.36&longitude=104.97&current=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&timezone=Asia%2FJakarta&forecast_days=1");
                    out = json.as_deref().and_then(|j| {
                        let temp = json_num(j, "temperature_2m")? as f32;
                        let code = json_num(j, "weather_code")? as i32;
                        // daily arrays: ambil angka pertama setelah key
                        let hi = json_array_first(j, "temperature_2m_max").unwrap_or(temp);
                        let lo = json_array_first(j, "temperature_2m_min").unwrap_or(temp);
                        Some((temp, hi, lo, code))
                    });
                    if out.is_some() {
                        break;
                    }
                }
                let _ = tx.send(out);
            });
        }
        if (self.page == 7 || self.page == 6)
            && (self.full.prayer.is_empty() || now - self.full.prayer_at > 3_600_000) {
            self.full.prayer_at = now;
            let tx = self.full.prayer_tx.clone();
            let (y, m, d, _, _) = today_ymd();
            let (lat, lon) = match self.full.value("prayerCity").as_str() {
                "Bandar Lampung" => (-5.45, 105.27),
                "Jakarta" => (-6.21, 106.85),
                "Surabaya" => (-7.26, 112.74),
                "Medan" => (3.59, 98.67),
                "Makassar" => (-5.15, 119.43),
                _ => (-5.36, 104.97),
            };
            // Koordinat kota terpilih saja; app tidak pernah
            // mengakses lokasi Windows (tidak memicu indikator tray).
            std::thread::spawn(move || {
                let path = format!(
                    "/v1/timings/{d:02}-{m:02}-{y}?latitude={lat}&longitude={lon}&method=20");
                let json = https_get("api.aladhan.com", &path);
                let mut out = Vec::new();
                if let Some(j) = json.as_deref() {
                    for name in ["Fajr", "Dhuhr", "Asr", "Maghrib", "Isha"] {
                        if let Some(t) = json_string(j, name) {
                            out.push((name.to_string(),
                                      t.get(..5).unwrap_or(&t).to_string()));
                        }
                    }
                }
                let _ = tx.send(out);
            });
        }
    }

    pub fn send_ai(&mut self) {
        if self.full.ai_busy {
            self.toast("Ask AI is sending",
                       "Wait for the reply, then send again.");
            return;
        }
        let provider = self.full.ai_provider;
        let model = if self.full.ai_model.trim().is_empty() {
            DEFAULT_MODELS[provider].to_string()
        } else {
            self.full.ai_model.trim().to_string()
        };
        let key = self.full.ai_key.trim().to_string();
        let user_prompt = self.full.ai_input.trim().to_string();
        let (sendable, retained) =
            crate::attachments::sendable_ids(&self.full.ai_attach, provider);
        if user_prompt.is_empty() && sendable.is_empty() {
            let first_bad = self.full.ai_attach.iter()
                .find(|a| retained.contains(&a.id)).cloned();
            if let Some(att) = first_bad {
                let err = self.attachment_error(&att)
                    .unwrap_or_else(|| "Cannot be sent".into());
                self.full.ai_chat = true;
                self.toast(&att.name, &err);
            }
            return;
        }
        self.full.ai_chat = true;
        if provider != 3 && key.is_empty() {
            self.full.ai_msgs.push((false,
                "Add an API key above to start. It is stored only on this PC. Attachments stay in the tray.".into()));
            self.full.page_scroll = f32::MAX / 2.0;
            self.full.needs_draw = true;
            return;
        }
        if key.contains('\r') || key.contains('\n') {
            self.full.ai_msgs.push((false,
                "That API key contains a line break. Paste it again without spaces or new lines. Attachments stay in the tray.".into()));
            self.full.page_scroll = f32::MAX / 2.0;
            self.full.needs_draw = true;
            return;
        }
        let prompt = if user_prompt.is_empty() {
            "Please review the attached file(s).".to_string()
        } else {
            user_prompt.clone()
        };
        // Lampiran tidak valid/tidak didukung provider tetap
        // di tray dan disebut eksplisit, tidak dibuang diam.
        if !retained.is_empty() {
            let names: Vec<String> = self.full.ai_attach.iter()
                .filter(|a| retained.contains(&a.id))
                .map(|a| a.name.clone()).collect();
            self.toast(
                &format!("{} attachment{} not sent", retained.len(),
                         if retained.len() == 1 { "" } else { "s" }),
                &format!("{} stays in the tray. Remove or switch provider, then send again.",
                         names.join(", ")));
        }
        let sent_atts: Vec<crate::attachments::AiAttachment> =
            self.full.ai_attach.iter()
                .filter(|a| sendable.contains(&a.id)).cloned().collect();
        let mut bubble = prompt.clone();
        for att in &sent_atts {
            bubble += &format!("\n📎 {}", att.name);
        }
        // Retry sesudah gagal dengan prompt sama memakai ulang
        // bubble user yang sama (error lama dibuang), bukan
        // menduplikasi percakapan.
        let reuse = self.full.ai_failed_bubble.filter(|&idx| {
            idx < self.full.ai_msgs.len()
                && self.full.ai_msgs[idx].0
                && (self.full.ai_msgs[idx].1 == bubble
                    || self.full.ai_msgs[idx].1.starts_with(&prompt))
        });
        let history: Vec<(bool, String)> = if self.full.on("aiKeepHistory") {
            let upto = reuse.unwrap_or(self.full.ai_msgs.len());
            self.full.ai_msgs[..upto].iter().rev().take(12)
                .rev().cloned().collect()
        } else {
            Vec::new()
        };
        let bubble_idx = if let Some(idx) = reuse {
            self.full.ai_msgs.truncate(idx + 1);
            self.full.ai_msgs[idx].1 = bubble;
            idx
        } else {
            self.full.ai_msgs.push((true, bubble));
            self.full.ai_msgs.len() - 1
        };
        self.full.ai_failed_bubble = None;
        self.full.page_scroll = f32::MAX / 2.0;
        self.full.ai_busy = true;
        let send_id = self.full.ai_send_next_id;
        self.full.ai_send_next_id += 1;
        self.full.ai_pending = Some(PendingAiSend {
            send_id,
            ids: sendable.clone(),
            prompt: user_prompt.clone(),
            bubble: bubble_idx,
        });
        let tx = self.full.ai_tx.clone();
        std::thread::spawn(move || {
            let outcome = match prepare_attachments(&sent_atts, provider) {
                Ok(prepared) => AiOutcome {
                    send_id,
                    ids: sendable.clone(),
                    prompt: user_prompt.clone(),
                    error_id: None,
                    result: ai_request_multimodal(
                        provider, &model, &key, &history, &prompt,
                        &prepared),
                },
                Err((error_id, message)) => AiOutcome {
                    send_id,
                    ids: sendable.clone(),
                    prompt: user_prompt.clone(),
                    error_id,
                    result: Err(message),
                },
            };
            let _ = tx.send(outcome);
        });
        self.full.needs_draw = true;
    }
    pub fn do_translate(&mut self) {
        let text = self.full.tr_in.trim().to_string();
        if text.is_empty() || self.full.tr_busy {
            return;
        }
        self.full.tr_busy = true;
        self.full.tr_status.clear();
        let from_code = self.full.tr_from.clone();
        let to_code = self.full.tr_to.clone();
        let from = self.tr_lang(&from_code);
        let to = self.tr_lang(&to_code);
        let provider = self.full.ai_provider;
        let model = if self.full.ai_model.trim().is_empty() {
            DEFAULT_MODELS[provider].to_string()
        } else {
            self.full.ai_model.trim().to_string()
        };
        let key = self.full.ai_key.trim().to_string();
        let reading_on = self.full.on("trReading");
        let tx = self.full.tr_tx.clone();
        std::thread::spawn(move || {
            let use_ai = provider == 3 || !key.is_empty();
            let out = if use_ai {
                let source_desc = if from_code == "auto" {
                    "the detected source language".to_string()
                } else {
                    format!("{} ({})", from.ai_name, from.code)
                };
                let prompt = format!(
                    "Translate the text below from {source_desc} to {} ({}). \
Reply with ONLY one JSON object, no markdown, with string keys: \
\"translation\", \"reading\", \"source_reading\", \"detected_language\", \
\"kana\", \"simplified\", \"traditional\". \
translation = translation in the target script. \
reading = {} for the translation when the target uses a non-Latin script, otherwise empty string. \
source_reading = Latin transliteration/romanization of the source text when it uses a non-Latin script, otherwise empty string. \
detected_language = ISO language code of the source text. \
kana = Japanese translation in kana only when target is Japanese, otherwise empty string. \
simplified/traditional = Chinese translation in Simplified/Traditional characters when target is Chinese, otherwise empty strings. \
For Japanese reading use Hepburn romaji with macrons. For Chinese reading use Hanyu Pinyin with tone marks. \
Preserve meaning, tone, line breaks and formatting. Do not explain.

{}",
                    to.ai_name, to.code,
                    to.reading.unwrap_or("Latin transliteration"),
                    text);
                ai_request(provider, &model, &key, &[(true, prompt)])
                    .and_then(|raw| crate::translate::parse_ai_translation(&raw))
            } else if from_code == to_code {
                // Pasangan sama tanpa AI: teks apa adanya, reading
                // lokal bila deterministik.
                Ok(crate::translate::TranslateOutcome {
                    translation: text.clone(),
                    reading: crate::translate::local_reading(&text, &to_code),
                    source_reading: crate::translate::local_reading(
                        &text, &from_code),
                    detected_language: Some(from_code.clone()),
                    ..Default::default()
                })
            } else {
                // MyMemory gratis tanpa key. Auto detect memakai
                // source literal "Autodetect" yang didukung API.
                let src = if from_code == "auto" {
                    "Autodetect".to_string()
                } else {
                    from_code.clone()
                };
                // Batas MyMemory ±500 karakter/request: potong
                // per baris/kalimat, gabung lagi berurutan.
                let mut chunks: Vec<String> = Vec::new();
                let mut cur = String::new();
                for part in text.split_inclusive('\n') {
                    let mut rest = part;
                    while rest.chars().count() > 450 {
                        let cut = rest.char_indices().nth(450)
                            .map(|(i, _)| i).unwrap_or(rest.len());
                        let (head, tail) = rest.split_at(cut);
                        if !cur.is_empty() {
                            chunks.push(std::mem::take(&mut cur));
                        }
                        chunks.push(head.to_string());
                        rest = tail;
                    }
                    if cur.chars().count() + rest.chars().count() > 450
                        && !cur.is_empty() {
                        chunks.push(std::mem::take(&mut cur));
                    }
                    cur += rest;
                }
                if !cur.is_empty() || chunks.is_empty() {
                    chunks.push(cur);
                }
                let mut translated = String::new();
                let mut detected: Option<String> = None;
                let mut failure: Option<String> = None;
                for chunk in &chunks {
                    if chunk.trim().is_empty() {
                        translated += chunk;
                        continue;
                    }
                    let path = format!("/get?q={}&langpair={}|{}",
                        url_encode(chunk), src, to_code);
                    match https_get("api.mymemory.translated.net", &path) {
                        Some(j) => {
                            let status = json_string(&j, "responseStatus")
                                .unwrap_or_default();
                            let body = json_string(&j, "translatedText")
                                .unwrap_or_default();
                            if !status.is_empty() && status != "200" {
                                failure = Some(if body.is_empty() {
                                    format!("Translation failed ({status}).")
                                } else {
                                    format!("Translation failed: {}",
                                            truncate(&body, 300))
                                });
                                break;
                            }
                            if body.is_empty() {
                                failure = Some(
                                    "Translation failed. The free service returned no text.".into());
                                break;
                            }
                            if detected.is_none() {
                                detected = json_string(&j, "detectedLanguage")
                                    .or_else(|| json_string(
                                        &j, "sourceLanguage"));
                            }
                            translated += &body;
                        }
                        None => {
                            failure = Some(
                                "Translation failed. Check your connection.".into());
                            break;
                        }
                    }
                }
                match failure {
                    Some(e) => Err(e),
                    None => Ok(crate::translate::TranslateOutcome {
                        reading: crate::translate::local_reading(
                            &translated, &to_code),
                        source_reading: if from_code == "auto" {
                            None
                        } else {
                            crate::translate::local_reading(&text, &from_code)
                        },
                        translation: translated,
                        detected_language: detected,
                        ..Default::default()
                    }),
                }
            };
            // Reading lokal deterministik mengisi yang kosong
            // (kana/Hangul/Cyrillic/Greek); script kontekstual
            // dibiarkan kosong -> UI bilang unavailable.
            let out = out.map(|mut o| {
                if reading_on && o.reading.as_deref()
                    .map(|r| r.trim().is_empty()).unwrap_or(true) {
                    o.reading = crate::translate::local_reading(
                        &o.translation, &to_code);
                }
                if reading_on && from_code != "auto"
                    && o.source_reading.as_deref()
                        .map(|r| r.trim().is_empty()).unwrap_or(true) {
                    o.source_reading = crate::translate::local_reading(
                        &text, &from_code);
                }
                o
            });
            let _ = tx.send(out);
        });
        self.full.needs_draw = true;
    }

    pub fn import_calendar(&mut self) {
        let url = self.full.cal_url.trim().to_string();
        if url.is_empty() {
            self.full.cal_status =
                "Paste the secret iCal address (https://calendar.google.com/calendar/ical/…/basic.ics).".into();
            return;
        }
        self.full.cal_status = "Importing…".into();
        self.full.save();
        let tx = self.full.cal_tx.clone();
        std::thread::spawn(move || {
            let out = fetch_ics(&url).map(|text| parse_ics(&text));
            let _ = tx.send(out);
        });
        self.full.needs_draw = true;
    }

    pub fn ocr_paste(&mut self) {
        // Gambar clipboard (CF_DIB) -> BMP bytes -> AI vision bila
        // ada key; tanpa key beri tahu jujur.
        match clip_image_bmp() {
            Some(bytes) => self.ocr_bytes(bytes, "image/bmp"),
            None => {
                if let Some(t) = clip_get() {
                    self.full.ocr_text = t;
                    self.full.ocr_status = "Pasted text. Edit it below.".into();
                } else {
                    self.full.ocr_status =
                        "No image on the clipboard. Copy a screenshot first (Win+Shift+S).".into();
                }
            }
        }
        self.full.needs_draw = true;
    }
    pub fn ocr_file(&mut self, path: &str) {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mime = if path.to_lowercase().ends_with(".png") {
                    "image/png"
                } else {
                    "image/jpeg"
                };
                self.ocr_bytes(bytes, mime);
            }
            Err(_) => {
                self.full.ocr_status = "Could not read that file.".into();
            }
        }
        self.full.needs_draw = true;
    }
    fn ocr_bytes(&mut self, bytes: Vec<u8>, mime: &str) {
        // OCR lokal Windows dulu (tanpa key, gambar tidak keluar
        // PC); AI vision hanya fallback bila lokal gagal dan ada
        // key cloud tersimpan.
        self.full.ocr_status = "Reading image on this PC…".into();
        let provider = self.full.ai_provider;
        let key = self.full.ai_key.trim().to_string();
        let model = if self.full.ai_model.trim().is_empty() {
            DEFAULT_MODELS[provider].to_string()
        } else {
            self.full.ai_model.trim().to_string()
        };
        let tx = self.full.tr_tx.clone();
        let mime = mime.to_string();
        std::thread::spawn(move || {
            let out = match windows_ocr(&bytes) {
                Ok(text) => Ok(crate::translate::TranslateOutcome {
                    translation: text, ..Default::default() }),
                Err(local_err) => {
                    if provider != 3 && !key.is_empty() {
                        let b64 = base64(&bytes);
                        ai_vision(provider, &model, &key, &b64, &mime)
                            .map(|text| crate::translate::TranslateOutcome {
                                translation: text, ..Default::default() })
                    } else {
                        Err(local_err)
                    }
                }
            };
            let _ = tx.send(out);
        });
        self.full.tr_busy = true;
        self.full.ocr_pending = true;
    }

    /* Dipanggil tiap tick dari step utama. */
    pub fn full_step(&mut self, hwnd: HWND, dt: f32) {
        let now = now_tick();
        self.update_step();
        // Animasi Shelf: vacuum clear selesai -> kosongkan;
        // ghost kedaluwarsa dibuang; selama animasi redraw terus.
        if let Some(start) = self.full.shelf_clear_at {
            let total = 320 + self.full.shelf.len().min(8) as u64 * 60;
            if now.saturating_sub(start) > total {
                self.full.shelf.clear();
                self.full.shelf_clear_at = None;
                self.full.shelf_scroll = 0.0;
                self.full.save();
            }
            self.full.needs_draw = true;
        }
        self.full.shelf_ghosts.retain(|(_, start, _)| {
            now.saturating_sub(*start) < 340
        });
        if !self.full.shelf_ghosts.is_empty()
            || (self.full.shelf_success_at > 0
                && now.saturating_sub(self.full.shelf_success_at) < 900)
            || (self.full.shelf_new_at > 0
                && now.saturating_sub(self.full.shelf_new_at)
                    < 600 + self.full.shelf_new_count as u64 * 70)
            || now < self.full.ai_copied_until
            || self.full.shelf_drag_over {
            self.full.needs_draw = true;
        }
        // Timer
        if self.full.timer_running {
            self.full.timer_left -= dt;
            self.full.needs_draw = true;
            if self.full.timer_left <= 0.0 {
                self.full.timer_left = 0.0;
                self.full.timer_running = false;
                if self.full.on("sounds") { beep(); }
                let mins = (self.full.timer_total / 60.0) as u32;
                let total = self.full.timer_total;
                self.toast_action("Timer done",
                    &format!("{}:{:02} countdown finished.",
                             mins, (total % 60.0) as u32),
                    ToastAction::Timer(total));
            }
        }
        // Pomodoro selesai -> toast (step utama sudah ganti fase)
        // Clipboard capture (default off)
        if self.full.on("clipboardCapture") && now - self.full.clip_poll_at > 1000 {
            self.full.clip_poll_at = now;
            if let Some(t) = clip_get() {
                if t != self.full.last_clip {
                    self.full.last_clip = t.clone();
                    if !self.full.clip.iter().any(|(_, x)| *x == t) {
                        self.full.clip.insert(0, (false, t));
                        self.full.clip.truncate(60);
                        self.full.save();
                        self.full.needs_draw = true;
                    }
                }
            }
        }
        // Hasil jaringan
        while let Ok(out) = self.full.weather_rx.try_recv() {
            self.full.weather_loading = false;
            match out {
                Some(w) => {
                    self.full.weather = Some(w);
                    self.full.weather_state = "Partly cloudy";
                }
                None => {
                    self.full.weather_state = "Could not load weather";
                    self.full.weather_fail_at = now;
                    self.full.weather_at = 0;
                }
            }
            self.full.needs_draw = true;
        }
        // Retry otomatis saat halaman Widgets/Today terbuka dan
        // fetch sebelumnya gagal (jeda 15 dtk, tidak spam).
        if self.expanded && (self.page == 6 || self.page == 14)
            && self.full.weather.is_none() && !self.full.weather_loading
            && now.saturating_sub(self.full.weather_fail_at) > 15_000 {
            self.ensure_data();
        }
        while let Ok(list) = self.full.prayer_rx.try_recv() {
            if !list.is_empty() {
                self.full.prayer = list;
            }
            self.full.needs_draw = true;
        }
        while let Ok(out) = self.full.ai_rx.try_recv() {
            let pending = self.full.ai_pending.take();
            let matches = pending.as_ref()
                .map(|p| p.send_id == out.send_id).unwrap_or(false);
            if !matches {
                // Hasil basi (chat dibersihkan dsb): jangan
                // mengubah tray/input kiriman yang lebih baru.
                if pending.is_some() {
                    self.full.ai_pending = pending;
                }
                continue;
            }
            self.full.ai_busy = false;
            match out.result {
                Ok(text) => {
                    // Sukses saja yang membersihkan tray (id
                    // terkirim) + prompt yang belum berubah.
                    for id in &out.ids {
                        self.full.ai_attach.retain(|a| a.id != *id);
                        self.attach_bmps.remove(id);
                    }
                    let content_w = if self.full.ai_attach.is_empty() {
                        0.0
                    } else {
                        self.full.ai_attach.len() as f32 * 156.0 - 8.0
                    };
                    self.full.ai_attach_scroll = self.full.ai_attach_scroll
                        .clamp(0.0, (content_w - (FULL_W - 68.0)).max(0.0));
                    if self.full.ai_input.trim() == out.prompt
                        || self.full.ai_input.trim().is_empty() {
                        self.full.ai_input.clear();
                    }
                    self.full.ai_failed_bubble = None;
                    self.full.ai_msgs.push((false, text));
                }
                Err(e) => {
                    // Gagal: tray + prompt tetap untuk retry;
                    // chip penyebab ditandai bila diketahui.
                    if let Some(id) = out.error_id {
                        if let Some(att) = self.full.ai_attach.iter_mut()
                            .find(|a| a.id == id) {
                            att.error = Some(e.clone());
                        }
                        if let Some(pos) = self.full.ai_attach.iter()
                            .position(|a| a.id == id) {
                            self.full.ai_attach_scroll =
                                (pos as f32 * 156.0)
                                    .min((self.full.ai_attach.len() as f32
                                        * 156.0 - 8.0
                                        - (FULL_W - 68.0)).max(0.0));
                        }
                    }
                    if let Some(p) = &pending {
                        self.full.ai_failed_bubble = Some(p.bubble);
                    }
                    self.full.ai_msgs.push((false, e));
                }
            }
            self.full.page_scroll = f32::MAX / 2.0;
            self.full.needs_draw = true;
        }
        while let Ok(out) = self.full.tr_rx.try_recv() {
            self.full.tr_busy = false;
            let was_ocr = self.full.ocr_pending;
            self.full.ocr_pending = false;
            if self.full.ai_tr_pending {
                self.full.ai_tr_pending = false;
                self.full.ai_busy = false;
                match out {
                    Ok(o) => {
                        let mut msg = o.translation;
                        if let Some(r) = o.reading.as_deref()
                            .filter(|r| !r.trim().is_empty()) {
                            msg += &format!("
Reading: {r}");
                        }
                        self.full.ai_msgs.push((false, msg));
                    }
                    Err(e) => self.full.ai_msgs.push((false, e)),
                }
                self.full.page_scroll = f32::MAX / 2.0;
                self.full.needs_draw = true;
                continue;
            }
            match out {
                Ok(o) => {
                    if was_ocr {
                        self.full.ocr_text = o.translation;
                        self.full.ocr_status =
                            "Done. Edit the text below.".into();
                    } else {
                        self.full.tr_out = o.translation;
                        self.full.tr_out_reading =
                            o.reading.unwrap_or_default();
                        self.full.tr_in_reading =
                            o.source_reading.unwrap_or_default();
                        self.full.tr_kana = o.kana.unwrap_or_default();
                        self.full.tr_simplified =
                            o.simplified.unwrap_or_default();
                        self.full.tr_traditional =
                            o.traditional.unwrap_or_default();
                        self.full.tr_detected = o.detected_language
                            .and_then(|d| crate::translate::language(&d)
                                .map(|l| l.code.to_string())
                                .or_else(|| crate::translate::language_by_name(&d)
                                    .map(|l| l.code.to_string())))
                            .unwrap_or_default();
                        self.full.tr_reading_stale = false;
                        self.full.tr_out_scroll = 0.0;
                        let to_code = self.full.tr_to.clone();
                        let to = self.tr_lang(&to_code);
                        self.full.tr_status = if self.full.on("trReading")
                            && to.non_latin
                            && self.full.tr_out_reading.trim().is_empty() {
                            if self.full.ai_provider == 3
                                || !self.full.ai_key.trim().is_empty() {
                                "Reading unavailable for this result.".into()
                            } else {
                                "Reading unavailable without AI provider.".into()
                            }
                        } else if self.full.tr_from == self.full.tr_to {
                            "Same language — text kept as-is.".into()
                        } else {
                            String::new()
                        };
                    }
                }
                Err(e) => {
                    if was_ocr {
                        self.full.ocr_status = e;
                    } else {
                        self.full.tr_status = e.clone();
                        if self.full.tr_out.trim().is_empty() {
                            self.full.tr_out = e;
                        } else {
                            self.toast("Translation failed", &e);
                        }
                    }
                }
            }
            self.full.needs_draw = true;
        }
        while let Ok(out) = self.full.cal_rx.try_recv() {
            match out {
                Ok(events) if !events.is_empty() => {
                    let n = events.len();
                    self.full.cal_events = events;
                    self.full.cal_status = format!(
                        "Imported {n} events from Google Calendar. Stored only on this PC.");
                    self.full.save();
                }
                Ok(_) => {
                    self.full.cal_status =
                        "No events found in that ICS. Check the URL/file and try again.".into();
                }
                Err(e) => {
                    self.full.cal_status = format!(
                        "Import failed ({e}). In Google Calendar: Settings → your calendar → Secret address in iCal format. Or download the .ics and use ICS file.");
                }
            }
            self.full.needs_draw = true;
        }
        // Toast aksi berpindah permukaan mengikuti panel:
        // pill -> kartu panel saat panel kebuka, kartu panel
        // -> pill saat panel nutup, sisa umur dipertahankan
        // supaya tombol tidak hilang di tengah jalan.
        if self.expanded && self.full.settings_hwnd == 0
            && self.full.toast_msg.is_none()
            && self.full.pill_toast.as_ref()
                .map(|t| t.action.is_some()).unwrap_or(false) {
            self.full.toast_msg = self.full.pill_toast.take();
            self.full.needs_draw = true;
        }
        if !self.expanded && self.full.settings_hwnd == 0
            && self.full.pill_toast.is_none() && self.toast.is_none()
            && self.full.toast_msg.as_ref()
                .map(|t| t.action.is_some()).unwrap_or(false) {
            self.full.pill_toast = self.full.toast_msg.take();
            self.full.needs_draw = true;
        }
        // Toast/HUD kedaluwarsa. Umur pill dijeda selama tidak
        // terlihat (panel terbuka, Settings terbuka, notif
        // Windows tampil) dan selama kursor di atas toast aksi
        // (sedang dibaca/mau diklik, pola Undo).
        if let Some(t) = &mut self.full.pill_toast {
            let (mx, my) = self.full.mouse;
            let px = (WIN_W as f32 - self.w) / 2.0;
            let hovering = t.action.is_some()
                && mx >= px && mx <= px + self.w
                && my >= 0.0 && my <= self.h;
            if (self.expanded && self.full.settings_hwnd == 0)
                || self.full.settings_hwnd != 0
                || self.toast.is_some() || hovering {
                t.until += (dt * 1000.0) as u64;
            } else if now > t.until {
                self.full.pill_toast = None;
                self.hover_latch = true;
                self.full.needs_draw = true;
            }
        }
        // Flush antrean toast pill: polos basi >20 dtk dibuang,
        // aksi >180 dtk; tampil di panel bila sedang terbuka,
        // selain itu di pill idle begitu prioritas di atasnya
        // kosong. Durasi tampil penuh sejak benar-benar tampil.
        self.full.pill_toast_queue.retain(|q| {
            let max_age = if q.action.is_some() { 180_000 } else { 20_000 };
            now.saturating_sub(q.queued) <= max_age
        });
        if self.full.pill_toast.is_none()
            && !self.full.pill_toast_queue.is_empty() {
            if self.expanded && self.full.settings_hwnd == 0
                && self.full.toast_msg.is_none() {
                let q = self.full.pill_toast_queue.remove(0);
                let dur = if q.action.is_some() { q.dur } else { 8000 };
                self.full.toast_msg = Some(PillToast {
                    title: q.title, body: q.body,
                    until: now + dur, dur, action: q.action,
                });
                self.full.needs_draw = true;
            } else if !self.expanded && self.full.settings_hwnd == 0
                && self.toast.is_none()
                && self.charge_toast.is_none()
                && self.device_toast.is_none()
                && self.full.hud.is_none() {
                let q = self.full.pill_toast_queue.remove(0);
                self.full.pill_toast = Some(PillToast {
                    title: q.title, body: q.body,
                    until: now + q.dur, dur: q.dur, action: q.action,
                });
                self.full.needs_draw = true;
            }
        }
        if let Some(t) = &mut self.full.toast_msg {
            if self.full.settings_hwnd != 0 {
                t.until += (dt * 1000.0) as u64;
            } else if now > t.until {
                self.full.toast_msg = None;
                self.full.needs_draw = true;
            }
        }
        // Snooze reminder jatuh tempo: Water/Prayer/Todo
        // mengingatkan lagi (aksi yang sama), hanya bila
        // syaratnya masih berlaku.
        if self.full.water_snooze_at > 0 && now >= self.full.water_snooze_at {
            self.full.water_snooze_at = 0;
            let goal: u32 = self.full.value("waterGoal")
                .parse().unwrap_or(1500);
            if self.full.on("waterReminder") && self.water_ml < goal {
                self.toast_action("Time to drink",
                    &format!("{} ml of {} ml today.", self.water_ml, goal),
                    ToastAction::Water);
            }
        }
        if let Some((due, name, time)) = self.full.prayer_snooze.clone() {
            if now >= due {
                self.full.prayer_snooze = None;
                self.toast_action(&format!("{name} {time}"),
                    "Prayer time in Pringsewu.",
                    ToastAction::Prayer(name, time));
                if self.full.on("prayerSound") && self.full.on("sounds") {
                    beep();
                }
                // Snooze tidak mengulang pause media.
            }
        }
        if self.full.todo_snooze_at > 0 && now >= self.full.todo_snooze_at {
            self.full.todo_snooze_at = 0;
            let today = today_days();
            let left = self.todos.iter()
                .filter(|t| t.2 == today && !t.0).count();
            if left > 0 {
                self.full.todo_remind_at = now;
                self.toast_action("To-do reminder",
                    &format!("{left} task(s) left today."),
                    ToastAction::Todo);
                if self.full.on("sounds") { beep(); }
            }
        }
        // Bar HUD smooth persis preview (.hud-bar i transition
        // width .18s ease-out): nilai gambar mengejar target
        // gradual tiap frame, tidak lompat per langkah 10%.
        if let Some((_, target, _)) = self.full.hud {
            let k = 1.0 - (-dt / 0.055).exp();
            self.full.hud_disp += (target - self.full.hud_disp) * k;
            if (target - self.full.hud_disp).abs() < 0.001 {
                self.full.hud_disp = target;
            }
            self.full.needs_draw = true;
        }
        if let Some((_, _, until)) = self.full.hud {
            if now > until {
                self.full.hud = None;
                self.full.needs_draw = true;
            }
        }
        // Flush HUD antre: panel sudah nutup + tidak ada toast
        // lain -> tampil di pill idle 1800 ms (preview
        // flushPendingHud). Antre >6 dtk dibuang (basi).
        if !self.expanded && self.toast.is_none()
            && self.charge_toast.is_none() && self.device_toast.is_none()
            && self.full.hud.is_none() && self.full.pill_toast.is_none() {
            if let Some((label, frac, queued)) = self.full.hud_pending.take() {
                if now.saturating_sub(queued) <= 6000 {
                    self.full.hud = Some((label, frac, now + 1800));
                }
                self.full.needs_draw = true;
            }
        }
        // HUD volume (hanya bila toggle on, default off)
        if self.full.on("hudVolume") {
            if let Some(v) = volume_get() {
                if self.full.last_vol >= 0.0 && (v - self.full.last_vol).abs() > 0.005
                    && self.drag != Drag::Volume {
                    self.queue_hud(format!("Volume {}%", (v * 100.0) as i32), v);
                }
                self.full.last_vol = v;
            }
        }
        // HUD Caps Lock (default off)
        if self.full.on("hudCaps") {
            let caps = unsafe { GetKeyState(0x14) } & 1 != 0;
            if caps != self.full.caps {
                self.full.caps = caps;
                self.queue_hud(
                    if caps { "Caps Lock on".into() } else { "Caps Lock off".into() },
                    if caps { 1.0 } else { 0.0 });
            }
        }
        // HUD brightness (default off): nilai dibaca thread
        // latar dari tiga sumber (WMI/LCD/DDC), full_step
        // hanya membandingkan atomic. HUD terpicu bila sumber
        // mana pun berubah; nilai tampil dari sumber yang
        // berubah, prioritas WMI > LCD > DDC.
        {
            use std::sync::atomic::Ordering;
            let watch = self.full.on("hudBrightness");
            BRIGHT_WATCH.store(watch, Ordering::Relaxed);
            if watch {
                ensure_bright_thread();
                if now.saturating_sub(self.full.bright_poll_at) >= 100 {
                    self.full.bright_poll_at = now;
                    let wmi = BRIGHT_WMI.load(Ordering::Relaxed);
                    let lcd = BRIGHT_LCD.load(Ordering::Relaxed);
                    let ddc = BRIGHT_DDC.load(Ordering::Relaxed);
                    let ch_wmi = wmi >= 0 && self.full.last_bright_wmi >= 0
                        && wmi != self.full.last_bright_wmi;
                    let ch_lcd = lcd >= 0 && self.full.last_bright_lcd >= 0
                        && lcd != self.full.last_bright_lcd;
                    let ch_ddc = ddc >= 0 && self.full.last_bright_ddc >= 0
                        && ddc != self.full.last_bright_ddc;
                    let shown = if ch_wmi { Some(wmi) }
                        else if ch_lcd { Some(lcd) }
                        else if ch_ddc { Some(ddc) } else { None };
                    if let Some(b) = shown {
                        self.queue_hud(format!("Brightness {b}%"),
                                       b as f32 / 100.0);
                        self.full.last_bright = b;
                    }
                    if wmi >= 0 { self.full.last_bright_wmi = wmi; }
                    if lcd >= 0 { self.full.last_bright_lcd = lcd; }
                    if ddc >= 0 { self.full.last_bright_ddc = ddc; }
                }
            }
        }
        if self.full.on("hudLanguage") {
            unsafe {
                let fg = GetForegroundWindow();
                let tid = GetWindowThreadProcessId(fg, None);
                let lang = GetKeyboardLayout(tid).0 as usize as u32 & 0xFFFF;
                if self.full.last_lang != 0 && lang != self.full.last_lang {
                    self.queue_hud(format!("Input language {lang:04X}"), 1.0);
                }
                self.full.last_lang = lang;
            }
        }
        if self.full.on("hudWifi") && now % 5000 < 50 {
            let state = if wifi_connected() { "1" } else { "0" };
            if !self.full.last_wifi.is_empty() && state != self.full.last_wifi {
                self.queue_hud(
                    if state == "1" { "Wi-Fi connected".into() }
                    else { "Wi-Fi disconnected".into() },
                    if state == "1" { 1.0 } else { 0.0 });
            }
            self.full.last_wifi = state.into();
        }
        // Reminder Todo: tugas hari ini belum selesai, 08.00
        // (start) / 18.00 (end), diulang tiap Snooze menit.
        if self.full.on("todoReminderStart")
            || self.full.on("todoReminderEnd") {
            let (_, _, _, hh, mm) = today_ymd();
            let due = (self.full.on("todoReminderStart") && hh == 8)
                || (self.full.on("todoReminderEnd") && hh == 18);
            let snooze_ms: u64 = self.full.value("todoSnooze")
                .parse::<u64>().unwrap_or(5) * 60_000;
            if due && mm < 59
                && now.saturating_sub(self.full.todo_remind_at) >= snooze_ms {
                let today = today_days();
                let left = self.todos.iter()
                    .filter(|t| t.2 == today && !t.0).count();
                if left > 0 {
                    self.full.todo_remind_at = now;
                    self.full.todo_snooze_at = 0;
                    self.toast_action("To-do reminder",
                        &format!("{left} task(s) left today."),
                        ToastAction::Todo);
                    if self.full.on("sounds") { beep(); }
                    }
            }
        }
        // Backup harian (default on): JSON kecil ke Documents
        if self.full.on("dailyBackup") {
            let (y, m, d, _, _) = today_ymd();
            let today = format!("{y}-{m:02}-{d:02}");
            if self.full.backup_done_day != today {
                self.full.backup_done_day = today;
                self.write_backup();
                self.full.save();
            }
        }
        // Pomodoro fase berganti (expiry alami di step utama;
        // manual switch menyinkronkan prev_pomo_focus sehingga
        // tidak toast palsu) -> toast aksi bila toggle on.
        // Fase berikutnya menunggu pilihan (step utama menahan
        // pomo_running); notify off = auto-jalan seperti lama.
        if self.pomo_focus != self.full.prev_pomo_focus {
            self.full.prev_pomo_focus = self.pomo_focus;
            if self.full.on("pomoNotify") {
                if self.full.on("sounds") { beep(); }
                if self.pomo_focus {
                    let mins = self.full.value("pomoFocus")
                        .parse::<u32>().unwrap_or(25);
                    self.toast_action("Break done",
                        &format!("Back to {mins} minutes of focus."),
                        ToastAction::PomoBreakDone);
                } else {
                    let mins = self.full.value("pomoBreak")
                        .parse::<u32>().unwrap_or(5);
                    self.toast_action("Focus done",
                        &format!("Time for a {mins}-minute break."),
                        ToastAction::PomoFocusDone);
                }
            }
        }
        // Reminder water/prayer (cek tiap menit)
        if now - self.full.reminder_at > 60_000 {
            self.full.reminder_at = now;
            let (_, _, _, hh, mm) = today_ymd();
            if self.full.on("waterReminder") && (8..18).contains(&hh) && mm == 0 {
                let goal: u32 = self.full.value("waterGoal").parse().unwrap_or(1500);
                if self.water_ml < goal {
                    self.full.water_snooze_at = 0;
                    self.toast_action("Time to drink",
                        &format!("{} ml of {} ml today.", self.water_ml, goal),
                        ToastAction::Water);
                    }
            }
            if self.full.on("prayerReminder") || self.full.on("prayerBefore10") {
                let now_min = hh as i32 * 60 + mm as i32;
                for (name, time) in self.full.prayer.clone() {
                    if let Some(t) = parse_hhmm(&time) {
                        if (self.full.on("prayerReminder") && t == now_min)
                            || (self.full.on("prayerBefore10") && t - 10 == now_min) {
                            self.full.prayer_snooze = None;
                            self.toast_action(&format!("{name} {time}"),
                                "Prayer time in Pringsewu.",
                                ToastAction::Prayer(name.clone(),
                                                    time.clone()));
                            if self.full.on("prayerSound")
                                && self.full.on("sounds") { beep(); }
                            if self.full.on("prayerPauseMedia")
                                && t == now_min {
                                media_control("pause");
                            }
                                    }
                    }
                }
            }
        }
        // Shortcut global (default off)
        {
            let ctrl = unsafe { GetAsyncKeyState(0x11) } < 0;
            let alt = unsafe { GetAsyncKeyState(0x12) } < 0;
            let space = unsafe { GetAsyncKeyState(0x20) } < 0;
            let tkey = unsafe { GetAsyncKeyState(0x54) } < 0;
            let down = ctrl && alt && (space || tkey);
            if down && !self.full.shortcut_down {
                if space && self.full.on("aiShortcut") {
                        self.goto(5);
                    self.focus_field("ai");
                } else if tkey && self.full.on("ocrShortcut") {
                        self.goto(9);
                }
            }
            self.full.shortcut_down = down;
        }
        // Settings window ikut digambar ulang
        if self.full.settings_hwnd != 0 && self.full.needs_draw {
            let sh = HWND(self.full.settings_hwnd as *mut std::ffi::c_void);
            self.draw_settings(sh);
        }
        let _ = hwnd;
    }

    pub fn write_backup(&self) {
        let dir = backup_dir_path(&self.full.value("backupDir"));
        let _ = std::fs::create_dir_all(&dir);
        let (y, m, d, _, _) = today_ymd();
        let path = dir.join(format!("notch-native-{y}-{m:02}-{d:02}.json"));
        // API key tidak pernah masuk backup.
        let mut out = String::from("{\n");
        out += &format!("\"water_ml\": {},\n\"todos\": [", self.water_ml);
        for (i, (done, task, date)) in self.todos.iter().enumerate() {
            if i > 0 { out += ", "; }
            let (yy, mm, dd) = civil_from_days(*date);
            out += &format!("{{\"done\": {}, \"task\": \"{}\", \"date\": \"{yy}-{mm:02}-{dd:02}\"}}",
                            done, json_escape(task));
        }
        out += "],\n\"notes\": [";
        for (i, n) in self.full.notes.iter().enumerate() {
            if i > 0 { out += ", "; }
            out += &format!("\"{}\"", json_escape(n));
        }
        out += "],\n\"settings\": {";
        let mut first = true;
        for (k, v) in &self.full.set {
            if !first { out += ", "; }
            first = false;
            out += &format!("\"set_{k}\": {}", if *v { 1 } else { 0 });
        }
        for (k, v) in &self.full.val {
            // Update bookkeeping is machine/version specific:
            // never restore a stale downloaded-installer path.
            if k.starts_with("update") || k == "lastRunVersion" {
                continue;
            }
            if !first { out += ", "; }
            first = false;
            out += &format!("\"val_{k}\": \"{}\"", json_escape(v));
        }
        out += &format!("}},\n\"notifications\": {}\n}}\n", self.history.len());
        let _ = std::fs::write(path, out);
        // Simpan 7 terakhir
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut files: Vec<_> = entries.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map(|e| e == "json").unwrap_or(false))
                .collect();
            files.sort();
            while files.len() > 7 {
                let _ = std::fs::remove_file(files.remove(0));
            }
        }
    }
}

pub fn json_array_first(json: &str, key: &str) -> Option<f32> {
    let pat = format!("\"{key}\":[");
    let start = json.find(&pat)? + pat.len();
    let rest = json[start..].trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

pub fn ai_request(provider: usize, model: &str, key: &str,
                  history: &[(bool, String)]) -> std::result::Result<String, String> {
    if key.contains('\r') || key.contains('\n') {
        return Err("That API key contains a line break. Paste it again without spaces or new lines.".into());
    }
    match provider {
        0 => {
            // Gemini
            let mut parts = String::new();
            for (is_user, msg) in history {
                if !parts.is_empty() { parts += ","; }
                parts += &format!("{{\"role\":\"{}\",\"parts\":[{{\"text\":\"{}\"}}]}}",
                    if *is_user { "user" } else { "model" }, json_escape(msg));
            }
            let body = format!("{{\"contents\":[{parts}]}}");
            let path = format!("/v1beta/models/{}:generateContent", url_encode(model));
            let headers = format!("Content-Type: application/json\r\nx-goog-api-key: {key}\r\n");
            let json = https_post("generativelanguage.googleapis.com", &path,
                                  &headers, &body)
                .ok_or("Could not reach Gemini. Check your connection.")?;
            gemini_text(&json)
                .ok_or_else(|| ai_error(&json, "Gemini"))
        }
        1 => {
            let mut msgs = String::new();
            for (is_user, msg) in history {
                if !msgs.is_empty() { msgs += ","; }
                msgs += &format!("{{\"role\":\"{}\",\"content\":\"{}\"}}",
                    if *is_user { "user" } else { "assistant" }, json_escape(msg));
            }
            let body = format!("{{\"model\":\"{}\",\"messages\":[{msgs}]}}",
                               json_escape(model));
            let headers = format!(
                "Content-Type: application/json\r\nAuthorization: Bearer {key}\r\n");
            let json = https_post("api.openai.com", "/v1/chat/completions",
                                  &headers, &body)
                .ok_or("Could not reach OpenAI. Check your connection.")?;
            json_string(&json, "content")
                .ok_or_else(|| ai_error(&json, "OpenAI"))
        }
        2 => {
            let mut msgs = String::new();
            for (is_user, msg) in history {
                if !msgs.is_empty() { msgs += ","; }
                msgs += &format!("{{\"role\":\"{}\",\"content\":\"{}\"}}",
                    if *is_user { "user" } else { "assistant" }, json_escape(msg));
            }
            let body = format!(
                "{{\"model\":\"{}\",\"max_tokens\":1024,\"messages\":[{msgs}]}}",
                json_escape(model));
            let headers = format!(
                "Content-Type: application/json\r\nx-api-key: {key}\r\nanthropic-version: 2023-06-01\r\n");
            let json = https_post("api.anthropic.com", "/v1/messages",
                                  &headers, &body)
                .ok_or("Could not reach Claude. Check your connection.")?;
            json_string(&json, "text")
                .ok_or_else(|| ai_error(&json, "Claude"))
        }
        _ => {
            // Ollama lokal http://localhost:11434 (tanpa TLS: pakai
            // WinHTTP non-secure lewat https_post tidak bisa; beri
            // pesan jujur bila gagal)
            let prompt = history.last().map(|x| x.1.clone()).unwrap_or_default();
            let body = format!("{{\"model\":\"{}\",\"prompt\":\"{}\",\"stream\":false}}",
                               json_escape(model), json_escape(&prompt));
            match http_post_local(11434, "/api/generate", &body) {
                Some(json) => json_string(&json, "response")
                    .ok_or_else(|| ai_error(&json, "Ollama")),
                None => Err("Could not reach Ollama at localhost:11434. Is it running?".into()),
            }
        }
    }
}

/* Gabungkan semua part "text" kandidat Gemini (jawaban bisa
   terpecah beberapa part; thought summary tidak diminta jadi
   tidak ikut). None bila tidak ada teks sama sekali. */
pub fn gemini_text(json: &str) -> Option<String> {
    let mut out = String::new();
    let mut from = 0usize;
    while let Some((s, end)) = json_string_from(json, "text", from) {
        out += &s;
        from = end;
    }
    if out.trim().is_empty() { None } else { Some(out) }
}

pub fn ai_error(json: &str, who: &str) -> String {
    // Error asli provider: Gemini/OpenAI/Claude {"error":{...,
    // "message":...,"status"/"type":...}}, Ollama {"error":"..."}.
    if let Some(msg) = json_string(json, "message") {
        let tag = json_string(json, "status")
            .or_else(|| json_string(json, "type"))
            .map(|s| format!(" [{s}]")).unwrap_or_default();
        return format!("{who} error{tag}: {}", truncate(&msg, 2000));
    }
    if let Some(msg) = json_string(json, "error") {
        return format!("{who} error: {}", truncate(&msg, 2000));
    }
    // Gemini menolak/menghentikan tanpa teks: tampilkan alasannya.
    if let Some(reason) = json_string(json, "blockReason") {
        return format!("{who} blocked the prompt ({reason}).");
    }
    if let Some(reason) = json_string(json, "finishReason") {
        if reason != "STOP" {
            return format!("{who} stopped without text ({reason}).");
        }
    }
    // Terakhir: potongan respons asli, bukan tebakan generik.
    let raw: String = json.chars().filter(|c| !c.is_control())
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{who} returned no text. Response: {}", truncate(&raw, 2000))
}

/* OCR lokal Windows (Windows.Media.Ocr, mesin yang sama dengan
   Snipping Tool): gambar tidak keluar PC, tanpa API key.
   Decode WIC -> BGRA -> SoftwareBitmap -> OcrEngine bahasa
   profil pengguna (fallback en-US bila terpasang). Gambar kecil
   diperbesar 2x (teks screenshot kecil lebih kebaca), gambar
   sangat besar diturunkan ke maks 4000px. */
pub fn windows_ocr(bytes: &[u8]) -> std::result::Result<String, String> {
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Security::Cryptography::CryptographicBuffer;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| "Could not start the Windows image decoder.".to_string())?;
        let stream = SHCreateMemStream(Some(bytes))
            .ok_or("Could not read that image.".to_string())?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(),
                                     WICDecodeMetadataCacheOnDemand)
            .map_err(|_| "That image format is not supported.".to_string())?;
        let frame = decoder.GetFrame(0)
            .map_err(|_| "That image format is not supported.".to_string())?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h)
            .map_err(|_| "Could not read that image.".to_string())?;
        if w == 0 || h == 0 {
            return Err("Could not read that image.".into());
        }
        let longest = w.max(h);
        let (tw, th) = if longest > 4000 {
            (w * 4000 / longest, h * 4000 / longest)
        } else if longest < 1200 {
            (w * 2, h * 2)
        } else {
            (w, h)
        };
        let source: IWICBitmapSource = if (tw, th) != (w, h) {
            let scaler = factory.CreateBitmapScaler()
                .map_err(|_| "Could not resize that image.".to_string())?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)
                .map_err(|_| "Could not resize that image.".to_string())?;
            scaler.cast()
                .map_err(|_| "Could not resize that image.".to_string())?
        } else {
            frame.cast()
                .map_err(|_| "Could not read that image.".to_string())?
        };
        let converter = factory.CreateFormatConverter()
            .map_err(|_| "Could not read that image.".to_string())?;
        converter.Initialize(&source, &GUID_WICPixelFormat32bppBGRA,
                             WICBitmapDitherTypeNone, None, 0.0,
                             WICBitmapPaletteTypeCustom)
            .map_err(|_| "Could not read that image.".to_string())?;
        let stride = tw * 4;
        let mut px = vec![0u8; (stride * th) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut px)
            .map_err(|_| "Could not read that image.".to_string())?;
        // Alpha dipaksa opaque: screenshot transparan tidak
        // membuat teks hilang di mesin OCR.
        for chunk in px.chunks_exact_mut(4) {
            chunk[3] = 255;
        }
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .ok()
            .or_else(|| {
                let lang = Language::CreateLanguage(&HSTRING::from("en-US")).ok()?;
                if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
                    OcrEngine::TryCreateFromLanguage(&lang).ok()
                } else {
                    None
                }
            })
            .ok_or("Windows OCR language is not installed. Add a language pack in Windows Settings, or add an AI API key on the Ask AI page.".to_string())?;
        let buffer = CryptographicBuffer::CreateFromByteArray(&px)
            .map_err(|_| "Could not read that image.".to_string())?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer, BitmapPixelFormat::Bgra8, tw as i32, th as i32)
            .map_err(|_| "Could not read that image.".to_string())?;
        let result = engine.RecognizeAsync(&bitmap)
            .and_then(|op| op.get())
            .map_err(|_| "Windows OCR could not read that image.".to_string())?;
        // Baris per baris supaya hasil sama susunan screenshot.
        let mut lines: Vec<String> = Vec::new();
        if let Ok(ocr_lines) = result.Lines() {
            for line in ocr_lines {
                if let Ok(t) = line.Text() {
                    let t = t.to_string();
                    if !t.trim().is_empty() {
                        lines.push(t);
                    }
                }
            }
        }
        let text = if lines.is_empty() {
            result.Text().map(|t| t.to_string()).unwrap_or_default()
        } else {
            lines.join("\n")
        };
        if text.trim().is_empty() {
            Err("No text found in that image.".into())
        } else {
            Ok(text)
        }
    }
}

pub fn ai_vision(provider: usize, model: &str, key: &str,
                 b64: &str, mime: &str) -> std::result::Result<String, String> {
    if key.contains('\r') || key.contains('\n') {
        return Err("That API key contains a line break. Paste it again without spaces or new lines.".into());
    }
    let prompt = "Read all text in this image exactly. Reply with only the text.";
    match provider {
        0 => {
            let body = format!(
                "{{\"contents\":[{{\"role\":\"user\",\"parts\":[{{\"text\":\"{prompt}\"}},{{\"inline_data\":{{\"mime_type\":\"{mime}\",\"data\":\"{b64}\"}}}}]}}]}}");
            let path = format!("/v1beta/models/{}:generateContent", url_encode(model));
            let headers = format!("Content-Type: application/json\r\nx-goog-api-key: {key}\r\n");
            let json = https_post("generativelanguage.googleapis.com", &path,
                                  &headers, &body)
                .ok_or("Could not reach Gemini.")?;
            gemini_text(&json).ok_or_else(|| ai_error(&json, "Gemini"))
        }
        1 => {
            let body = format!(
                "{{\"model\":\"{}\",\"messages\":[{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"{prompt}\"}},{{\"type\":\"image_url\",\"image_url\":{{\"url\":\"data:{mime};base64,{b64}\"}}}}]}}]}}",
                json_escape(model));
            let headers = format!(
                "Content-Type: application/json\r\nAuthorization: Bearer {key}\r\n");
            let json = https_post("api.openai.com", "/v1/chat/completions",
                                  &headers, &body)
                .ok_or("Could not reach OpenAI.")?;
            json_string(&json, "content").ok_or_else(|| ai_error(&json, "OpenAI"))
        }
        2 => {
            let body = format!(
                "{{\"model\":\"{}\",\"max_tokens\":1024,\"messages\":[{{\"role\":\"user\",\"content\":[{{\"type\":\"image\",\"source\":{{\"type\":\"base64\",\"media_type\":\"{mime}\",\"data\":\"{b64}\"}}}},{{\"type\":\"text\",\"text\":\"{prompt}\"}}]}}]}}",
                json_escape(model));
            let headers = format!(
                "Content-Type: application/json\r\nx-api-key: {key}\r\nanthropic-version: 2023-06-01\r\n");
            let json = https_post("api.anthropic.com", "/v1/messages",
                                  &headers, &body)
                .ok_or("Could not reach Claude.")?;
            json_string(&json, "text").ok_or_else(|| ai_error(&json, "Claude"))
        }
        _ => Err("AI vision needs a cloud AI key (Gemini/OpenAI/Claude).".into()),
    }
}

pub fn http_post_local(port: u16, path: &str, body: &str) -> Option<String> {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len());
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp).ok()?;
    resp.split_once("\r\n\r\n").map(|x| x.1.to_string())
}

pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else { '=' });
        out.push(if chunk.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn clip_image_bmp() -> Option<Vec<u8>> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut out = None;
        // CF_DIB = 8: BITMAPINFOHEADER + piksel; bungkus jadi BMP
        if let Ok(h) = GetClipboardData(8) {
            let size = GlobalSize(HGLOBAL(h.0));
            let ptr = GlobalLock(HGLOBAL(h.0));
            if !ptr.is_null() && size > 40 && size < 20_000_000 {
                let dib = std::slice::from_raw_parts(ptr as *const u8, size);
                let header_size = u32::from_le_bytes(
                    dib[0..4].try_into().unwrap_or([40, 0, 0, 0])) as usize;
                let mut bmp = Vec::with_capacity(size + 14);
                bmp.extend_from_slice(b"BM");
                bmp.extend_from_slice(&((size + 14) as u32).to_le_bytes());
                bmp.extend_from_slice(&[0, 0, 0, 0]);
                bmp.extend_from_slice(&((14 + header_size) as u32).to_le_bytes());
                bmp.extend_from_slice(dib);
                out = Some(bmp);
                let _ = GlobalUnlock(HGLOBAL(h.0));
            }
        }
        let _ = CloseClipboard();
        out
    }
}

pub fn fetch_ics(url: &str) -> std::result::Result<String, String> {
    let rest = url.strip_prefix("https://")
        .ok_or("URL must start with https://")?;
    let (host, path) = rest.split_once('/')
        .ok_or("That does not look like an ICS URL.")?;
    https_get(host, &format!("/{path}"))
        .ok_or_else(|| "network error".to_string())
}

pub fn parse_ics(text: &str) -> Vec<(i64, String)> {
    // Unfold baris lanjutan, ambil SUMMARY + DTSTART per VEVENT.
    let unfolded = text.replace("\r\n ", "").replace("\n ", "");
    let mut events = Vec::new();
    let mut title = String::new();
    let mut start: Option<i64> = None;
    for line in unfolded.lines() {
        let line = line.trim_end();
        if line == "BEGIN:VEVENT" {
            title.clear();
            start = None;
        } else if let Some(v) = line.strip_prefix("SUMMARY:") {
            title = v.replace("\\,", ",").replace("\\n", " ");
        } else if line.starts_with("DTSTART") {
            if let Some((_, v)) = line.split_once(':') {
                start = parse_ics_time(v.trim());
            }
        } else if line == "END:VEVENT" {
            if let Some(t) = start {
                events.push((t, if title.is_empty() {
                    "(no title)".into()
                } else {
                    title.clone()
                }));
            }
        }
    }
    events.sort();
    events
}

pub fn parse_ics_time(v: &str) -> Option<i64> {
    // 20261226T133000 / 20261226T133000Z / 20261226 (all-day)
    let digits: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return None;
    }
    let y: i64 = digits[0..4].parse().ok()?;
    let m: i64 = digits[4..6].parse().ok()?;
    let d: i64 = digits[6..8].parse().ok()?;
    let (hh, mm) = if digits.len() >= 12 {
        (digits[8..10].parse::<i64>().ok()?,
         digits[10..12].parse::<i64>().ok()?)
    } else {
        (0, 0)
    };
    // Z = UTC; Indonesia WIB = UTC+7 (asumsi lokal Aru)
    let offset = if v.ends_with('Z') { 7 * 60 } else { 0 };
    Some(days_from_civil(y, m, d) * 1440 + hh * 60 + mm + offset)
}

/* ================= Auto-update =================
   Sumber hanya release resmi GitHub radalss/notch-native.
   Download tidak pernah auto-jalan; install hanya klik
   eksplisit sesudah size + SHA-256 terverifikasi. */

pub fn update_notes_short(notes: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for raw in notes.lines() {
        let mut line = raw.trim().trim_start_matches('#').trim()
            .trim_start_matches(['-', '*']).trim().to_string();
        line = line.replace("**", "").replace('`', "");
        if line.is_empty() || line.starts_with("http") {
            continue;
        }
        lines.push(line);
        if lines.len() >= 4 {
            break;
        }
    }
    let out = lines.join("\n");
    clamp_display_text(&out, 420)
}

/* Teks status/error update bisa panjang; potong dengan ellipsis
   supaya kartu tidak tumbuh tanpa batas. Yang digambar selalu
   hasil clamp ini, dan tinggi kartu diukur dari teks yang sama. */
pub fn clamp_display_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    text.chars().take(keep).collect::<String>().trim_end().to_string() + "…"
}

/* Geometri kartu Software update, satu sumber untuk tinggi kartu,
   posisi tombol, draw, klik, dan scroll Settings.
   Urutan vertikal (relatif ry):
     12 judul / Current
     38 status (status_h)
     +4, lalu baris Last checked 22
     [judul rilis 22 + notes (notes_h) + 6]
     [progress download 26]
     +12 gap, tombol 36, padding bawah 16
   Return (tinggi_total_termasuk_gap_bawah_10, offset_y_tombol).
   Tidak ada cap tinggi teks di sini: cap lama (status 54, notes 86)
   membuat teks panjang digambar melewati tombol dan kartu
   berikutnya (bug screenshot About v0.5.37). */
pub fn update_card_metrics(status_h: f32, has_release: bool,
                           notes_h: f32, downloading: bool)
    -> (f32, f32) {
    let status_h = if status_h.is_finite() { status_h.max(0.0) } else { 0.0 };
    let notes_h = if notes_h.is_finite() { notes_h.max(0.0) } else { 0.0 };
    let mut cy = 38.0 + status_h + 4.0 + 22.0;
    if has_release {
        cy += 22.0;
        if notes_h > 0.0 {
            cy += notes_h + 6.0;
        }
    }
    if downloading {
        cy += 26.0;
    }
    let buttons_y = cy + 12.0;
    let card_h = buttons_y + 36.0 + 16.0;
    (card_h + 10.0, buttons_y)
}

/* Tinggi kartu toggle dari tinggi deskripsi ter-wrap.
   Deskripsi digambar wrap selebar 392 (sebelum switch di x691),
   bukan satu baris terpotong di bawah switch. */
pub fn toggle_card_height(desc_h: f32) -> f32 {
    let desc_h = if desc_h.is_finite() { desc_h.max(0.0) } else { 0.0 };
    (33.0 + desc_h + 10.0).max(62.0)
}

fn update_now_display() -> String {
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November",
        "December",
    ];
    let (y, m, d, hh, mm) = today_ymd();
    format!("{d} {} {y}, {hh:02}:{mm:02}",
            MONTHS[((m - 1).clamp(0, 11)) as usize])
}

fn update_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs()).unwrap_or(0)
}

fn updates_dir() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("APPDATA"))
        .unwrap_or_else(|_| ".".into());
    std::path::Path::new(&base).join("NotchNative").join("updates")
}

fn github_host_allowed(host: &str) -> bool {
    matches!(host,
        "api.github.com" | "github.com"
        | "objects.githubusercontent.com"
        | "release-assets.githubusercontent.com")
}

fn parse_https_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.split_once('/') {
        Some((h, p)) => (h.to_string(), format!("/{p}")),
        None => (rest.to_string(), "/".to_string()),
    };
    if host.is_empty() || host.contains('@') || host.contains(':') {
        return None;
    }
    Some((host.to_ascii_lowercase(), path))
}

fn resolve_redirect(current: &str, location: &str) -> Option<String> {
    if location.starts_with("https://") {
        return Some(location.to_string());
    }
    let (host, path) = parse_https_url(current)?;
    if let Some(rest) = location.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    if location.starts_with('/') {
        return Some(format!("https://{host}{location}"));
    }
    let dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    Some(format!("https://{host}{dir}/{location}"))
}

struct GithubResponse {
    session: *mut std::ffi::c_void,
    conn: *mut std::ffi::c_void,
    req: *mut std::ffi::c_void,
    status: u32,
    location: Option<String>,
    content_length: Option<u64>,
}
impl Drop for GithubResponse {
    fn drop(&mut self) {
        use windows::Win32::Networking::WinHttp::WinHttpCloseHandle;
        unsafe {
            if !self.req.is_null() { let _ = WinHttpCloseHandle(self.req); }
            if !self.conn.is_null() { let _ = WinHttpCloseHandle(self.conn); }
            if !self.session.is_null() {
                let _ = WinHttpCloseHandle(self.session);
            }
        }
    }
}

fn github_open(url: &str) -> std::result::Result<GithubResponse, String> {
    use windows::Win32::Networking::WinHttp::*;
    let (host, path) = parse_https_url(url)
        .ok_or("Update URL is not valid HTTPS.")?;
    if !github_host_allowed(&host) {
        return Err(format!("Refused update host {host}."));
    }
    unsafe {
        let ua = format!("NotchIsland/{}", crate::VERSION);
        let ua_w: Vec<u16> = ua.encode_utf16()
            .chain(std::iter::once(0)).collect();
        let session = WinHttpOpen(PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, None, None, 0);
        if session.is_null() {
            return Err("Could not start the update check. Check your connection.".into());
        }
        let _ = WinHttpSetTimeouts(session, 8000, 8000, 8000, 30000);
        let host_w: Vec<u16> = host.encode_utf16()
            .chain(std::iter::once(0)).collect();
        let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        if conn.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("Could not reach GitHub. Check your connection.".into());
        }
        let path_w: Vec<u16> = path.encode_utf16()
            .chain(std::iter::once(0)).collect();
        let req = WinHttpOpenRequest(conn, w!("GET"),
            PCWSTR(path_w.as_ptr()), None, None,
            std::ptr::null(), WINHTTP_FLAG_SECURE);
        if req.is_null() {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err("Could not reach GitHub. Check your connection.".into());
        }
        // Redirect manual: host tujuan divalidasi ulang.
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes();
        let _ = WinHttpSetOption(Some(req),
            WINHTTP_OPTION_REDIRECT_POLICY, Some(&never));
        let headers = "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n";
        let headers_w: Vec<u16> = headers.encode_utf16().collect();
        let sent = WinHttpSendRequest(req, Some(&headers_w),
            None, 0, 0, 0);
        if sent.is_err()
            || WinHttpReceiveResponse(req, std::ptr::null_mut()).is_err() {
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return Err("Could not reach GitHub. Check your connection.".into());
        }
        let mut status = 0u32;
        let mut len = 4u32;
        let mut index = 0u32;
        let _ = WinHttpQueryHeaders(req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None, Some(&mut status as *mut u32 as *mut std::ffi::c_void),
            &mut len, &mut index);
        let mut content_length = None;
        let mut cl = 0u32;
        let mut len2 = 4u32;
        let mut index2 = 0u32;
        if WinHttpQueryHeaders(req,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            None, Some(&mut cl as *mut u32 as *mut std::ffi::c_void),
            &mut len2, &mut index2).is_ok() {
            content_length = Some(cl as u64);
        }
        let mut location = None;
        let mut loc_len = 0u32;
        let mut loc_index = 0u32;
        let _ = WinHttpQueryHeaders(req, WINHTTP_QUERY_LOCATION,
            None, None, &mut loc_len, &mut loc_index);
        if loc_len > 0 && loc_len < 16_384 {
            let mut buf = vec![0u16; (loc_len as usize / 2) + 1];
            let mut got_len = loc_len;
            let mut got_index = 0u32;
            if WinHttpQueryHeaders(req, WINHTTP_QUERY_LOCATION,
                None, Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
                &mut got_len, &mut got_index).is_ok() {
                let units = (got_len as usize / 2).min(buf.len());
                let text = String::from_utf16_lossy(&buf[..units]);
                location = Some(text.trim_end_matches('\0').to_string());
            }
        }
        Ok(GithubResponse {
            session, conn, req, status, location, content_length,
        })
    }
}

fn github_status_error(status: u32) -> String {
    match status {
        403 | 429 => "GitHub rate limit reached. Try again later.".into(),
        404 => "No stable Notch Island release was found on GitHub.".into(),
        500..=599 => format!("GitHub returned an error ({status}). Try again later."),
        _ => format!("GitHub returned an error ({status})."),
    }
}

fn github_read_chunk(resp: &GithubResponse, buf: &mut [u8])
    -> std::result::Result<usize, String> {
    use windows::Win32::Networking::WinHttp::*;
    unsafe {
        let mut avail = 0u32;
        if WinHttpQueryDataAvailable(resp.req, &mut avail).is_err() {
            return Err("The GitHub download was interrupted.".into());
        }
        if avail == 0 {
            return Ok(0);
        }
        let want = (avail as usize).min(buf.len()) as u32;
        let mut read = 0u32;
        if WinHttpReadData(resp.req,
            buf.as_mut_ptr() as *mut std::ffi::c_void,
            want, &mut read).is_err() {
            return Err("The GitHub download was interrupted.".into());
        }
        Ok(read as usize)
    }
}

fn github_get_text(url: &str, max_bytes: usize)
    -> std::result::Result<String, String> {
    let mut current = url.to_string();
    for _ in 0..6 {
        let resp = github_open(&current)?;
        if (300..400).contains(&resp.status) {
            let Some(loc) = resp.location.clone() else {
                return Err("GitHub sent a redirect without a destination.".into());
            };
            current = resolve_redirect(&current, &loc)
                .ok_or("GitHub sent an invalid redirect.")?;
            continue;
        }
        if resp.status != 200 {
            return Err(github_status_error(resp.status));
        }
        let mut bytes = Vec::new();
        let mut buf = [0u8; 16_384];
        loop {
            let n = github_read_chunk(&resp, &mut buf)?;
            if n == 0 { break; }
            bytes.extend_from_slice(&buf[..n]);
            if bytes.len() > max_bytes {
                return Err("The GitHub response was unexpectedly large.".into());
            }
        }
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    Err("Too many redirects from GitHub.".into())
}

fn github_check_latest()
    -> std::result::Result<crate::update::ReleaseInfo, String> {
    let json = github_get_text(
        "https://api.github.com/repos/radalss/notch-native/releases/latest",
        1024 * 1024)?;
    let mut release = crate::update::parse_latest_release(&json)
        .map_err(|e| format!("Could not read the latest GitHub release: {e}"))?;
    // Checksum asset sebagai pembanding/cadangan digest API.
    if let Some(url) = release.checksum_url.clone() {
        if let Ok(text) = github_get_text(&url, 64 * 1024) {
            if let Some(sum) = crate::update::parse_checksum_file(
                &text, &release.asset_name) {
                match &release.sha256 {
                    Some(digest) if *digest != sum => {
                        return Err("GitHub checksum sources disagree. Update was not downloaded.".into());
                    }
                    None => release.sha256 = Some(sum),
                    _ => {}
                }
            }
        }
    }
    Ok(release)
}

fn github_download_installer(
    release: &crate::update::ReleaseInfo,
    cancel: &std::sync::atomic::AtomicBool,
    tx: &Sender<UpdateEvent>)
    -> std::result::Result<(String, String), String> {
    use std::io::Write;
    use std::sync::atomic::Ordering;
    if release.asset_size == 0 {
        return Err("GitHub did not report the installer size. Update was not downloaded.".into());
    }
    let Some(expected_sha) = release.sha256.clone() else {
        return Err("No SHA-256 checksum is available for this release, so it was not downloaded.".into());
    };
    let dir = updates_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|_| "Could not create the updates folder.".to_string())?;
    let final_path = dir.join(crate::update::installer_name(&release.version));
    let part_path = dir.join(format!("{}.part",
        crate::update::installer_name(&release.version)));
    let _ = std::fs::remove_file(&part_path);
    let result = (|| -> std::result::Result<(u64, String), String> {
        let mut current = release.asset_url.clone();
        let resp = loop {
            let resp = github_open(&current)?;
            if (300..400).contains(&resp.status) {
                let Some(loc) = resp.location.clone() else {
                    return Err("GitHub sent a redirect without a destination.".into());
                };
                current = resolve_redirect(&current, &loc)
                    .ok_or("GitHub sent an invalid redirect.")?;
                continue;
            }
            if resp.status != 200 {
                return Err(github_status_error(resp.status));
            }
            break resp;
        };
        if let Some(cl) = resp.content_length {
            if cl != release.asset_size {
                return Err("The installer size from GitHub does not match the release. Download stopped.".into());
            }
        }
        let mut file = std::fs::File::create(&part_path)
            .map_err(|_| "Could not create the update file.".to_string())?;
        let mut hasher = crate::update::Sha256::new();
        let mut done = 0u64;
        let mut last_sent = 0u64;
        let mut buf = [0u8; 32_768];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Download cancelled.".into());
            }
            let n = github_read_chunk(&resp, &mut buf)?;
            if n == 0 { break; }
            done += n as u64;
            if done > release.asset_size {
                return Err("The download was larger than the GitHub release size. Download stopped.".into());
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n])
                .map_err(|_| "Could not write the update file.".to_string())?;
            if done - last_sent >= 65_536 || done == release.asset_size {
                last_sent = done;
                let _ = tx.send(UpdateEvent::Progress(
                    done, release.asset_size));
            }
        }
        file.flush().map_err(|_| "Could not finish the update file.".to_string())?;
        Ok((done, hasher.finish_hex()))
    })();
    let (done, sha) = match result {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_file(&part_path);
            return Err(e);
        }
    };
    if done != release.asset_size {
        let _ = std::fs::remove_file(&part_path);
        return Err("The download ended early. Nothing was installed.".into());
    }
    if sha != expected_sha {
        let _ = std::fs::remove_file(&part_path);
        return Err("SHA-256 verification failed. The download was deleted and nothing was installed.".into());
    }
    let _ = std::fs::remove_file(&final_path);
    std::fs::rename(&part_path, &final_path)
        .map_err(|_| "Could not move the verified installer into place.".to_string())?;
    Ok((final_path.to_string_lossy().into_owned(), sha))
}

fn sha256_file(path: &std::path::Path)
    -> std::result::Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)
        .map_err(|_| "The downloaded installer could not be opened.".to_string())?;
    let mut hasher = crate::update::Sha256::new();
    let mut buf = [0u8; 32_768];
    loop {
        let n = file.read(&mut buf)
            .map_err(|_| "The downloaded installer could not be read.".to_string())?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish_hex())
}

impl State {
    /* Teks status yang benar-benar digambar (ter-clamp), supaya
       pengukuran tinggi dan draw memakai string yang sama. */
    pub fn update_status_display(&self) -> String {
        clamp_display_text(&self.full.update_status, 420)
    }

    pub fn update_card_height(&self) -> f32 {
        let status_h = self.wrap_height(
            &self.update_status_display(), 460.0, 12.5, false);
        let (has_release, notes_h) = match &self.full.update_release {
            Some(rel) if crate::update::is_newer(
                &rel.version, crate::VERSION) => {
                let notes = update_notes_short(&rel.notes);
                let nh = if notes.is_empty() { 0.0 } else {
                    self.wrap_height(&notes, 460.0, 12.0, false)
                };
                (true, nh)
            }
            _ => (false, 0.0),
        };
        update_card_metrics(status_h, has_release, notes_h,
                            self.full.update_downloading).0
    }

    pub fn toggle_row_height(&self, desc: &str) -> f32 {
        toggle_card_height(
            self.wrap_height(desc, 392.0, 12.5, false)) + 10.0
    }

    /* Tombol update satu sumber draw+klik:
       (action, label, rect, primary). */
    pub fn update_buttons(&self, ry: f32)
        -> Vec<(&'static str, String, (f32, f32, f32, f32), bool)> {
        let status_h = self.wrap_height(
            &self.update_status_display(), 460.0, 12.5, false);
        let (has_release, notes_h) = match &self.full.update_release {
            Some(rel) if crate::update::is_newer(
                &rel.version, crate::VERSION) => {
                let notes = update_notes_short(&rel.notes);
                (true, if notes.is_empty() { 0.0 } else {
                    self.wrap_height(&notes, 460.0, 12.0, false)
                })
            }
            _ => (false, 0.0),
        };
        let by = ry + update_card_metrics(
            status_h, has_release, notes_h,
            self.full.update_downloading).1;
        let mut out: Vec<(&'static str, String,
                          (f32, f32, f32, f32), bool)> = Vec::new();
        let mut x = 283.0f32;
        let mut push = |out: &mut Vec<(&'static str, String,
                                       (f32, f32, f32, f32), bool)>,
                        action: &'static str, label: &str,
                        w: f32, primary: bool| {
            out.push((action, label.to_string(), (x, by, w, 36.0), primary));
            x += w + 8.0;
        };
        if self.full.update_downloading {
            push(&mut out, "cancel", "Cancel download", 150.0, false);
        } else if self.full.update_downloaded.is_some() {
            push(&mut out, "install", "Install & restart", 150.0, true);
            push(&mut out, "later", "Later", 76.0, false);
            push(&mut out, "check",
                 if self.full.update_checking { "Checking…" }
                 else { "Check now" }, 104.0, false);
        } else if self.full.update_release.as_ref()
            .map(|r| crate::update::is_newer(&r.version, crate::VERSION))
            .unwrap_or(false) {
            push(&mut out, "download", "Download update", 150.0, true);
            push(&mut out, "later", "Later", 76.0, false);
            push(&mut out, "check",
                 if self.full.update_checking { "Checking…" }
                 else { "Check now" }, 104.0, false);
        } else {
            push(&mut out, "check",
                 if self.full.update_checking { "Checking…" }
                 else { "Check now" }, 116.0, true);
        }
        out
    }

    pub fn update_action(&mut self, action: &str) {
        match action {
            "check" => self.start_update_check(true),
            "download" => self.start_update_download(),
            "cancel" => {
                self.full.update_cancel.store(
                    true, std::sync::atomic::Ordering::Relaxed);
                self.full.update_status = "Cancelling download…".into();
            }
            "later" => {
                let version = self.full.value("updateDownloadedVersion");
                let version = if !version.is_empty() {
                    version
                } else {
                    self.full.update_release.as_ref()
                        .map(|r| r.version.clone()).unwrap_or_default()
                };
                if !version.is_empty() {
                    self.full.val.insert(
                        "updateDismissedVersion".into(), version.clone());
                    self.full.update_status = format!(
                        "Update v{version} postponed. It stays available here.");
                    self.full.save();
                }
            }
            "install" => self.install_downloaded_update(),
            _ => {}
        }
        self.full.needs_draw = true;
    }

    pub fn start_update_check(&mut self, manual: bool) {
        if self.full.update_checking || self.full.update_downloading {
            return;
        }
        self.full.update_checking = true;
        self.full.update_status =
            "Checking GitHub for the latest stable release…".into();
        self.full.needs_draw = true;
        let tx = self.full.update_tx.clone();
        std::thread::spawn(move || {
            let result = github_check_latest();
            let _ = tx.send(UpdateEvent::Checked(result, manual));
        });
    }

    pub fn start_update_download(&mut self) {
        if self.full.update_downloading || self.full.update_checking {
            return;
        }
        let Some(release) = self.full.update_release.clone() else {
            self.full.update_status =
                "Check for updates first.".into();
            return;
        };
        if !crate::update::is_newer(&release.version, crate::VERSION) {
            self.full.update_status = format!(
                "You are up to date (v{}).", crate::VERSION);
            return;
        }
        if self.full.update_downloaded.is_some()
            && self.full.value("updateDownloadedVersion") == release.version {
            self.full.update_status = format!(
                "Update v{} is already downloaded and verified. Ready to install.",
                release.version);
            return;
        }
        self.full.update_downloading = true;
        self.full.update_progress = 0.0;
        self.full.update_cancel.store(
            false, std::sync::atomic::Ordering::Relaxed);
        self.full.update_status = format!(
            "Downloading Notch Island v{} from GitHub…",
            release.version);
        self.full.needs_draw = true;
        let cancel = self.full.update_cancel.clone();
        let tx = self.full.update_tx.clone();
        std::thread::spawn(move || {
            let result = github_download_installer(&release, &cancel, &tx);
            let _ = tx.send(UpdateEvent::Downloaded(result));
        });
    }

    pub fn install_downloaded_update(&mut self) {
        let Some(path_text) = self.full.update_downloaded.clone() else {
            self.full.update_status =
                "Download the update first.".into();
            return;
        };
        let version = self.full.value("updateDownloadedVersion");
        let expected_sha = self.full.value("updateDownloadedSha256");
        let path = std::path::PathBuf::from(&path_text);
        if !crate::update::is_newer(&version, crate::VERSION)
            || expected_sha.len() != 64 || !path.is_file() {
            self.full.update_status =
                "The downloaded installer is missing or no longer valid. Download it again.".into();
            self.full.update_downloaded = None;
            return;
        }
        match sha256_file(&path) {
            Ok(sha) if sha == expected_sha => {}
            Ok(_) => {
                self.full.update_status =
                    "SHA-256 verification failed before install. Nothing was installed.".into();
                return;
            }
            Err(e) => {
                self.full.update_status = e;
                return;
            }
        }
        // Simpan semua state sebelum installer mengganti exe.
        // Installer per-user tidak menyentuh %APPDATA% data.
        self.full.save();
        save_state(self.water_ml, &self.todos);
        save_history(&self.history);
        // Launch tertunda 2 detik lewat PowerShell helper:
        // proses ini harus benar-benar keluar dulu supaya exe
        // tidak terkunci saat installer menimpanya dan mutex
        // single-instance sudah lepas saat /RELAUNCH jalan.
        // Thread internal tidak bisa dipakai (ikut mati saat
        // proses keluar). Path di-escape untuk string PS.
        let ps_path = path_text.replace('\'', "''");
        let helper = format!(
            "Start-Sleep -Seconds 2; Start-Process -FilePath '{ps_path}' -ArgumentList '/S','/RELAUNCH'");
        let launched = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden",
                   "-Command", &helper])
            .spawn()
            .or_else(|_| std::process::Command::new(&path)
                .args(["/S", "/RELAUNCH"]).spawn());
        match launched {
            Ok(_) => {
                self.full.update_status = format!(
                    "Installing v{version}. Notch Island will restart.");
                self.full.needs_draw = true;
                unsafe {
                    let main = HWND(self.main_hwnd
                        as *mut std::ffi::c_void);
                    let _ = DestroyWindow(main);
                }
            }
            Err(e) => {
                self.full.update_status = format!(
                    "Could not start the installer ({e}). The verified file is kept at {path_text}.");
                self.toast("Could not start installer",
                           "The verified download is kept in Settings > About.");
            }
        }
    }

    /* Dipanggil dari full_step: jadwal cek harian, hasil
       jaringan, toast sekali per versi, cleanup sesudah
       update terpasang. */
    pub fn update_step(&mut self) {
        let now = now_tick();
        if self.full.update_next_check == 0 {
            // Pertama jalan versi ini: cleanup + toast Updated.
            let last_run = self.full.value("lastRunVersion");
            if !last_run.is_empty() && last_run != crate::VERSION {
                let downloaded_version =
                    self.full.value("updateDownloadedVersion");
                if !crate::update::is_newer(&downloaded_version,
                                            crate::VERSION) {
                    if let Some(path) = self.full.update_downloaded.take() {
                        let p = std::path::PathBuf::from(&path);
                        if p.starts_with(updates_dir()) {
                            let _ = std::fs::remove_file(p);
                        }
                    }
                    self.full.val.remove("updateDownloadedVersion");
                    self.full.val.remove("updateDownloadedPath");
                    self.full.val.remove("updateDownloadedSha256");
                }
                if crate::update::is_newer(crate::VERSION, &last_run) {
                    self.toast(&format!("Updated to v{}", crate::VERSION),
                               "Settings and data were kept.");
                }
            }
            self.full.val.insert("lastRunVersion".into(),
                                 crate::VERSION.into());
            self.full.save();
            // Cek pertama ditunda 20 detik supaya startup
            // tidak menunggu jaringan; sesudah itu maks harian.
            let last_epoch: u64 = self.full.value("updateLastCheckedEpoch")
                .parse().unwrap_or(0);
            let age = update_epoch_secs().saturating_sub(last_epoch);
            self.full.update_next_check = if age >= 86_400 {
                now + 20_000
            } else {
                now + ((86_400 - age) * 1000).min(86_400_000)
            };
        }
        if self.full.on("autoUpdate")
            && now >= self.full.update_next_check
            && !self.full.update_checking
            && !self.full.update_downloading {
            self.full.update_next_check = now + 86_400_000;
            self.start_update_check(false);
        }
        while let Ok(event) = self.full.update_rx.try_recv() {
            match event {
                UpdateEvent::Progress(done, total) => {
                    self.full.update_progress = if total > 0 {
                        done as f32 / total as f32
                    } else {
                        -1.0
                    };
                    self.full.needs_draw = true;
                }
                UpdateEvent::Checked(result, manual) => {
                    self.full.update_checking = false;
                    self.full.val.insert(
                        "updateLastCheckedEpoch".into(),
                        update_epoch_secs().to_string());
                    self.full.val.insert(
                        "updateLastCheckedDisplay".into(),
                        update_now_display());
                    match result {
                        Ok(release) => {
                            if crate::update::is_newer(
                                &release.version, crate::VERSION) {
                                let version = release.version.clone();
                                self.full.update_release = Some(release);
                                if self.full.update_downloaded.is_some()
                                    && self.full.value(
                                        "updateDownloadedVersion") == version {
                                    self.full.update_status = format!(
                                        "Update v{version} downloaded and verified. Ready to install.");
                                } else {
                                    self.full.update_status = format!(
                                        "Update v{version} is available from GitHub.");
                                    let notified = self.full.value(
                                        "updateNotifiedVersion");
                                    let dismissed = self.full.value(
                                        "updateDismissedVersion");
                                    if notified != version
                                        && dismissed != version
                                        && (!manual
                                            || self.full.settings_hwnd == 0) {
                                        self.toast_action(
                                            &format!("Update v{version} available"),
                                            "Download it from Settings > About.",
                                            ToastAction::Update(version.clone()));
                                    }
                                    self.full.val.insert(
                                        "updateNotifiedVersion".into(),
                                        version);
                                }
                            } else {
                                self.full.update_release = None;
                                self.full.update_status = format!(
                                    "You are up to date (v{}).",
                                    crate::VERSION);
                            }
                        }
                        Err(e) => {
                            self.full.update_status = e;
                        }
                    }
                    self.full.save();
                    self.full.needs_draw = true;
                }
                UpdateEvent::Downloaded(result) => {
                    self.full.update_downloading = false;
                    match result {
                        Ok((path, sha)) => {
                            let version = self.full.update_release
                                .as_ref().map(|r| r.version.clone())
                                .unwrap_or_default();
                            self.full.update_progress = 1.0;
                            self.full.update_downloaded = Some(path.clone());
                            self.full.val.insert(
                                "updateDownloadedVersion".into(),
                                version.clone());
                            self.full.val.insert(
                                "updateDownloadedPath".into(), path);
                            self.full.val.insert(
                                "updateDownloadedSha256".into(), sha);
                            self.full.update_status = format!(
                                "Update v{version} downloaded and SHA-256 verified. Ready to install.");
                            self.toast(
                                &format!("Update v{version} downloaded"),
                                "Press Install & restart in Settings > About when ready.");
                        }
                        Err(e) => {
                            self.full.update_progress = 0.0;
                            self.full.update_status = e;
                        }
                    }
                    self.full.save();
                    self.full.needs_draw = true;
                }
            }
        }
    }
}

/* ================= Settings dedicated window ================= */

/* 18 menu urutan + glyph + warna persis preview SET_MENUS
   (+ Tools sebelum About): …Shelf, HUD & popups, Backup,
   Help, Tools, About. Clipboard & OCR bukan menu lagi;
   toggle-nya gabung ke Tools. */
pub const SETTINGS_MENUS: [(&str, &str, (f32, f32, f32), &str); 18] = [
    ("General", "⚙", (0.557, 0.557, 0.576), "Startup, size and the everyday behaviour of the notch."),
    ("Display", "▦", (0.039, 0.518, 1.000), "How the notch looks while it sits at the top of the screen."),
    ("Pages", "▤", (0.369, 0.361, 0.902), "Choose which pages appear in the dock and page arrows."),
    ("Appearance", "◐", (0.749, 0.353, 0.949), "Accent colour and surface style."),
    ("Music and lyrics", "♪", (0.984, 0.310, 0.420), "Lyrics in the pill and the album colour glow."),
    ("Notifications", "🔔", (1.000, 0.271, 0.227), "Windows notifications shown in the notch."),
    ("Widgets", "▣", (0.188, 0.820, 0.345), "Cards on the Widget page."),
    ("Ask AI", "✦", (0.753, 0.518, 0.988), "Provider, model and your own API key."),
    ("To-do", "✓", (0.188, 0.820, 0.345), "How the TodoList behaves."),
    ("Pomodoro", "◷", (0.702, 0.420, 1.000), "Focus and break lengths."),
    ("Water", "💧", (0.302, 0.698, 1.000), "Daily target and drink reminders."),
    ("Prayer", "☾", (0.392, 0.824, 1.000), "Prayer times for Pringsewu."),
    ("Shelf", "▭", (1.000, 0.761, 0.200), "Temporary file shelf behaviour."),
    ("HUD & popups", "▸", (1.000, 0.624, 0.039), "Battery and device popups in the pill."),
    ("Backup", "⤓", (0.039, 0.518, 1.000), "Daily local backup, export and restore your data."),
    ("Help", "?", (0.188, 0.820, 0.345), "How to use every page and tool."),
    ("Tools", "🧰", (0.392, 0.824, 1.000), "Clipboard, OCR, Timer, Calendar, Notes, Translate, HUD and reminders."),
    ("About", "i", (0.388, 0.388, 0.400), "Version and what is included."),
];

pub enum Row {
    Toggle(&'static str, &'static str, &'static str),
    Cycle(&'static str, &'static str, &'static [&'static str]),
    // Segmented preview .setwin-seg: semua pilihan kelihatan
    // (Standard|Minimalistic), bukan cycle yang cuma nunjukin
    // nilai aktif kecil-kecil sampai Aru ngira opsinya gaada.
    Seg(&'static str, &'static str, &'static str,
        &'static [(&'static str, &'static str)]),
    Action(&'static str, &'static str),
    AiProvider,
    AiModel,
    AiKey,
    Update,
    Info(&'static str),
    InfoDyn(String),
}


// Chooser: semua pilihan kelihatan (segmented/swatch),
// bukan cycle satu-satu. Label tampil per key.
pub fn chooser_label(key: &str, val: &str) -> String {
    match (key, val) {
        ("notchSize", "auto") => "Auto (display)".into(),
        ("notchSize", v) => format!("{v}%"),
        ("catSize", v) => format!("{v}%"),
        ("lyricOffset", "0") => "Off".into(),
        ("lyricOffset", v) => format!("{v}s"),
        ("tempUnit", "c") => "\u{b0}C".into(),
        ("tempUnit", "f") => "\u{b0}F".into(),
        ("todoSnooze", v) => format!("{v} min"),
        ("waterGoal", "1500") => "1.5 L".into(),
        ("waterGoal", "2000") => "2 L".into(),
        ("waterGoal", "2500") => "2.5 L".into(),
        ("waterGoal", "3000") => "3 L".into(),
        ("prayerLocation", "indonesia") => "Indonesia".into(),
        ("widgetLeft"|"widgetRight", "week") => "This week".into(),
        ("widgetLeft"|"widgetRight", "world") => "World clock".into(),
        (_, v) => {
            let mut c = v.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        }
    }
}
pub fn swatch_color(key: &str, val: &str) -> Option<(f32,f32,f32)> {
    match (key, val) {
        ("accent","pink") => Some((0.984,0.310,0.420)),
        ("accent","gold") => Some((1.000,0.761,0.200)),
        ("accent","blue") => Some((0.039,0.518,1.000)),
        ("accent","green") => Some((0.188,0.820,0.345)),
        ("accent","purple") => Some((0.749,0.353,0.949)),
        ("catFur","black") => Some((0.149,0.149,0.169)),
        ("catFur","white") => Some((0.961,0.961,0.969)),
        ("catFur","orange") => Some((1.000,0.624,0.039)),
        ("catFur","grey") => Some((0.557,0.557,0.576)),
        ("catEyes","white") => Some((0.961,0.961,0.969)),
        ("catEyes","green") => Some((0.188,0.820,0.345)),
        ("catEyes","blue") => Some((0.039,0.518,1.000)),
        ("catEyes","amber") => Some((1.000,0.749,0.000)),
        _ => None,
    }
}

pub fn settings_rows(menu: usize, backup_dir: &str) -> Vec<Row> {
    // Baris per menu sama preview notch-preview__5.html
    // (label + key settings WebView), Tools menu ekstra native.
    match menu {
        0 => vec![
            Row::Toggle("Start with Windows", "Open Notch Island when you sign in.", "autostart"),
            Row::Cycle("Notch size", "notchSize", &["auto", "100", "115", "130", "150"]),
            Row::Toggle("Minimal notch", "A smaller pill when nothing is playing.", "minimal"),
            Row::Toggle("Mascot", "Show the cat in the idle pill.", "mascot"),
            Row::Toggle("Date & time", "Show the full date and clock in the header.", "datetime"),
            Row::Toggle("Reminder sounds", "Play a sound with reminders.", "sounds"),
            Row::Toggle("Hide in full screen", "Hide the notch while a full-screen app or game runs.", "fullscreen"),
        ],
        1 => vec![
            Row::Cycle("Notch size", "notchSize", &["auto", "100", "115", "130", "150"]),
            Row::Toggle("Minimal notch", "A smaller pill when nothing is playing.", "minimal"),
            Row::Toggle("Mascot", "Show the Notch Island mascot in the pill.", "mascot"),
            Row::Toggle("Date & time", "The full date and clock beside the status ring.", "datetime"),
            Row::Toggle("Battery percentage", "The percentage beside the battery ring.", "batteryPct"),
            Row::Toggle("Equalizer bars", "Bars that follow the Windows audio level.", "equalizer"),
            Row::Seg("Display mode",
                     "Standard shows clock, battery and equalizer. Minimalistic shows only the cat; hover still opens the panel and toasts still appear.",
                     "displayMode",
                     &[("standard", "Standard"), ("minimalistic", "Minimalistic")]),
            Row::Cycle("Ring next to the clock", "ringMode", &["auto", "water", "todo", "off"]),
            Row::Seg("Minimal style",
                     "Cat only shows the cat. Almost hidden leaves a small pill with only the cat; hover brings it back.",
                     "minimalStyle",
                     &[("cat", "Cat only"), ("hidden", "Almost hidden")]),
            Row::Seg("Idle cat",
                     "After this long with no interaction, music or notifications, the pill shrinks to just the sleeping cat. Hover wakes it.",
                     "idleCatMode",
                     &[("off", "Off"), ("1", "1 min"), ("5", "5 min"), ("15", "15 min")]),
            Row::Seg("Layer mode",
                     "Always on top, behind apps so it never covers your work, or click-through while idle (hover the top edge to open).",
                     "layerMode",
                     &[("top", "Always on top"), ("behind", "Behind apps"),
                       ("clickthrough", "Click-through when idle")]),
        ],
        2 => vec![
            Row::Info("Choose which pages appear in the dock. Open any page from the All grid; Settings stays pinned on the right."),
            Row::Toggle("Today page", "Show the Today summary page.", "todayPage"),
            Row::Toggle("Notifications page", "Show the notification history page.", "notificationsPage"),
            Row::Toggle("Page icons", "Show icons in the dock.", "pageIcons"),
        ],
        3 => vec![
            Row::Cycle("Notch style", "notchStyle", &["classic", "floating"]),
            Row::Toggle("Glass", "Frosted glass surface.", "glass"),
            Row::Cycle("Open notch", "openMode", &["hover", "click"]),
            Row::Toggle("Page icons", "Show icons in the dock.", "pageIcons"),
            Row::Cycle("Animation speed", "animSpeed", &["slow", "normal", "fast"]),
            Row::Toggle("Motion blur", "Blur page transitions (uses more GPU).", "motionBlur"),
            Row::Cycle("Accent colour", "accent", &["pink", "gold", "blue", "green", "purple"]),
            Row::Toggle("Soft background", "Softer panel background.", "softBg"),
            Row::Toggle("Reduce motion", "Calmer animations.", "reducedMotion"),
            Row::Toggle("Cat mascot", "Show the cat in the idle pill.", "mascot"),
            Row::Cycle("Fur colour", "catFur", &["black", "white", "orange", "grey"]),
            Row::Cycle("Eye colour", "catEyes", &["white", "green", "blue", "amber"]),
            Row::Cycle("Accessory", "catAccessory", &["none", "bow", "hat", "glasses"]),
            Row::Cycle("Mascot size", "catSize", &["80", "100", "120"]),
        ],
        4 => vec![
            Row::Toggle("Show lyrics", "Allow the lyric toggle on the Music page.", "showLyrics"),
            Row::Cycle("Show lyrics earlier", "lyricOffset", &["0", "0.3", "0.6", "1"]),
            Row::Toggle("Lyrics in pill", "Current line in the idle pill after the toggle.", "lyricPill"),
            Row::Toggle("Album art in pill", "Album thumbnail next to the lyric line.", "albumArtPill"),
            Row::Info("Lyrics appear only after you press the quote button. Title, artist and duration are sent to LRCLIB."),
        ],
        5 => vec![
            Row::Toggle("Show message preview", "Show message text in the pill and history.", "notifPreview"),
            Row::Toggle("Today page", "Show the Today summary page.", "todayPage"),
            Row::Toggle("Notifications page", "Show the notification history page.", "notificationsPage"),
            Row::Toggle("Notification popup", "Pop the pill when a notification arrives.", "windowsToast"),
            Row::Toggle("Bell badge", "Yellow bell when a notification arrives.", "bellBadge"),
            Row::Toggle("Reminder sounds", "Play a sound with reminders.", "sounds"),
            Row::Action("Clear notification history", "clearHistory"),
        ],
        6 => vec![
            Row::Cycle("Left widget", "widgetLeft", &["weather", "week", "prayer", "water", "focus", "world", "battery", "moon", "countdown"]),
            Row::Cycle("Right widget", "widgetRight", &["week", "weather", "prayer", "water", "focus", "world", "battery", "moon", "countdown"]),
            Row::Cycle("Temperature", "tempUnit", &["c", "f"]),
        ],
        7 => vec![
            Row::AiProvider,
            Row::AiModel,
            Row::AiKey,
            Row::Toggle("Keep conversation context", "Send earlier messages with each question.", "aiKeepHistory"),
            Row::Toggle("Ask AI shortcut", "Ctrl+Alt+Space opens Ask AI.", "aiShortcut"),
            Row::Action("Clear AI chat", "clearAi"),
        ],
        8 => vec![
            Row::Toggle("Reminder when task starts", "Remind at the task start time.", "todoReminderStart"),
            Row::Toggle("Reminder when time is up", "Remind when the task time is up.", "todoReminderEnd"),
            Row::Cycle("Snooze", "todoSnooze", &["5", "10", "15"]),
            Row::Cycle("Week starts on", "weekStart", &["monday", "sunday"]),
            Row::Cycle("Default view", "todoDefaultView", &["month", "week"]),
            Row::Toggle("Show completed tasks", "Keep done tasks visible.", "todoShowDone"),
            Row::Toggle("Confirm before deleting", "Ask before a task is deleted.", "todoConfirmDelete"),
        ],
        9 => vec![
            Row::Cycle("Focus minutes", "pomoFocus", &["15", "25", "30", "45", "50"]),
            Row::Cycle("Break minutes", "pomoBreak", &["5", "10", "15"]),
            Row::Toggle("Notify when done", "Cat reminder when a session ends.", "pomoNotify"),
            Row::Toggle("Reminder sounds", "Play a sound with reminders.", "sounds"),
        ],
        10 => vec![
            Row::Toggle("Water reminder", "Remind you to drink during active hours.", "waterReminder"),
            Row::Cycle("Daily goal (ml)", "waterGoal", &["1500", "2000", "2500", "3000"]),
            Row::Action("Reset today's water", "resetWater"),
        ],
        11 => vec![
            Row::Cycle("City", "prayerCity", &["Pringsewu", "Bandar Lampung", "Jakarta", "Surabaya", "Medan", "Makassar"]),
            Row::Toggle("Reminder at prayer time", "Cat reminder at prayer time.", "prayerReminder"),
            Row::Toggle("Reminder 10 minutes before", "Also remind 10 minutes early.", "prayerBefore10"),
            Row::Toggle("Reminder sound", "Play a sound with the prayer reminder.", "prayerSound"),
            Row::Toggle("Pause media at prayer time", "Pause music when prayer time comes.", "prayerPauseMedia"),
            Row::Info("Times from Aladhan, Kemenag method (20)."),
        ],
        12 => vec![
            Row::Cycle("Click a file to", "shelfClick", &["open", "copy"]),
            Row::Toggle("Start with empty shelf", "Clear the shelf on every start.", "shelfStartEmpty"),
            Row::Toggle("Clipboard history", "Keep a local clipboard history (max 60).", "clipboardCapture"),
            Row::Toggle("Remember after restart", "Keep shelf files between restarts.", "shelfRemember"),
            Row::Toggle("Smart OCR shortcut", "Ctrl+Alt+T opens OCR.", "ocrShortcut"),
            Row::Action("Clear shelf", "clearShelf"),
        ],
        13 => vec![
            Row::Toggle("Volume", "Volume level in the pill when it changes.", "hudVolume"),
            Row::Toggle("Brightness", "Brightness level in the pill when it changes.", "hudBrightness"),
            Row::Toggle("Caps Lock", "Show Caps Lock on or off in the pill.", "hudCaps"),
            Row::Toggle("Input language", "Show the keyboard language when it changes.", "hudLanguage"),
            Row::Toggle("Battery", "Charging and unplugged animation in the pill.", "batteryToast"),
            Row::Toggle("Wi-Fi", "Popup when Wi-Fi connects or disconnects.", "hudWifi"),
            Row::Toggle("Bluetooth headset", "Popup when a Bluetooth headset connects or disconnects.", "hudBluetooth"),
            Row::Toggle("Other devices", "Connected and disconnected animation for USB drives and audio devices.", "deviceToast"),
            Row::Action("Test HUD (volume)", "testHud"),
            Row::Action("Test brightness (show read values)", "testBrightness"),
            Row::Action("Test charge animation", "testCharge"),
            Row::Action("Test device animation", "testDevice"),
        ],
        14 => vec![
            Row::Toggle("Daily backup", "Back up once a day to the backup folder below (keep 7).", "dailyBackup"),
            Row::InfoDyn(format!("Backup folder: {backup_dir}")),
            Row::Action("Choose backup folder…", "chooseBackupDir"),
            Row::Action("Use default folder", "defaultBackupDir"),
            Row::Action("Back up now", "backupNow"),
            Row::Action("Restore latest backup", "restoreBackup"),
            Row::Info("Backups never contain your API key."),
        ],
        15 => vec![
            Row::Info("Hover the pill to open it. Pin keeps it open. The grid button in the dock shows all pages; the dock scrolls sideways. Swipe two fingers sideways to change page."),
            Row::Info("Music: quote button toggles synced lyrics; click a lyric line to seek. Volume slider is on the right."),
            Row::Info("Shelf: drag files from Explorer over the pill to open Shelf, then drop. Originals are never moved. Drag a Shelf file out to copy it to another app."),
            Row::Info("Ask AI: attach up to 10 files (20 MB total) with the paperclip, drag and drop, or Ctrl+V for a screenshot. Gemini and Claude accept PDF; OpenAI accepts images and text in this app; Ollama is text-only here."),
            Row::Info("Updates: Settings > About checks the official GitHub releases. Downloads are verified with SHA-256 and never install until you press Install & restart."),
        ],
        16 => vec![
            Row::Toggle("Clipboard capture", "Keep a local clipboard history (max 60).", "clipboardCapture"),
            Row::Toggle("Smart OCR shortcut", "Ctrl+Alt+T opens OCR.", "ocrShortcut"),
            Row::Toggle("Ask AI shortcut", "Ctrl+Alt+Space opens Ask AI.", "aiShortcut"),
            Row::Action("Clear clipboard history", "clearClip"),
        ],
        _ => vec![
            Row::InfoDyn(format!("Notch Island — native v{}. Free, made by Aru.", crate::VERSION)),
            Row::Toggle("Automatically check for updates",
                        "Check GitHub once a day. Nothing downloads or installs without your click.",
                        "autoUpdate"),
            Row::Update,
            Row::Info("Sources: LRCLIB (lyrics), Open-Meteo (weather), Aladhan (prayer), GitHub (updates). No account and no tracking. Settings, API keys and files stay on this PC unless you send them to a service you choose."),
            Row::Action("Exit Notch Island", "exit"),
        ],
    }
}

impl State {
    /* Bawa Settings ke depan + fokus (v0.4.2): restore bila
       minimize, tegaskan topmost + ukuran 816x728 (scaling
       125% tidak boleh menyusutkan window), foreground, fokus.
       Pill tetap aktif. */
    fn raise_settings(&mut self, hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0,
                                 settings_phys_w(), settings_phys_h(),
                                 SWP_NOMOVE | SWP_SHOWWINDOW);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
        self.draw_settings(hwnd);
    }
    pub fn open_settings(&mut self) {
        unsafe {
            if self.full.settings_hwnd != 0 {
                let hwnd = HWND(self.full.settings_hwnd as *mut std::ffi::c_void);
                self.raise_settings(hwnd);
                return;
            }
            let instance = GetModuleHandleW(None).unwrap_or_default();
            let hinst = HINSTANCE(instance.0);
            let class_name: Vec<u16> = format!("NotchNativeSettings-{}",
                GetCurrentProcessId()).encode_utf16().chain(std::iter::once(0)).collect();
            let class = PCWSTR(class_name.as_ptr());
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
            let _ = RegisterClassExW(&wc);
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(monitor, &mut mi);
            // Fisik = logis 816x728 x skala universal, tengah work area.
            let (sw, sh) = (settings_phys_w(), settings_phys_h());
            let sx = mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - sw) / 2;
            let sy = mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - sh) / 2;
            if let Ok(hwnd) = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST, class, w!("Settings — Notch Island"),
                WS_POPUP, sx, sy, sw, sh, None, None, Some(hinst), None,
            ) {
                self.full.settings_hwnd = hwnd.0 as isize;
                SETTINGS_HWND.with(|c| c.set(self.full.settings_hwnd));
                self.raise_settings(hwnd);
            }
        }
    }


    // Layout chooser: pill/swatch wrap dalam lebar 460
    // (283..743). Return (x, y, w) relatif area pilihan.
    pub fn chooser_layout(&self, key: &str, options: &[&str]) -> Vec<(f32,f32,f32)> {
        let swatch = swatch_color(key, options[0]).is_some();
        let mut out = Vec::new();
        let (mut x, mut y) = (0.0f32, 0.0f32);
        let line_h = if swatch { 54.0 } else { 38.0 };
        for val in options {
            let w = if swatch {
                (self.measure_text(&chooser_label(key, val), 11.0, false) + 12.0).max(52.0)
            } else {
                self.measure_text(&chooser_label(key, val), 12.5, false) + 24.0
            };
            if x > 0.0 && x + w > 460.0 { x = 0.0; y += line_h; }
            out.push((x, y, w));
            x += w + 8.0;
        }
        out
    }
    pub fn chooser_height(&self, key: &str, options: &[&str]) -> f32 {
        let layout = self.chooser_layout(key, options);
        let swatch = swatch_color(key, options[0]).is_some();
        let last_y = layout.iter().map(|(_, y, _)| *y).fold(0.0f32, f32::max);
        34.0 + last_y + if swatch { 54.0 } else { 38.0 } + 10.0
    }

    pub fn draw_settings(&mut self, hwnd: HWND) {
        crate::press_begin_draw(1, self.page, self.full.all_open,
                                self.full.settings_menu);
        unsafe {
            let rc = RECT { left: 0, top: 0, right: self.dib_w, bottom: self.dib_h };
            let _ = self.rt.BindDC(self.mem_dc, &rc);
            self.rt.BeginDraw();
            // Layout logis 816x728 tetap, presentasi diskalakan universal.
            self.rt.SetTransform(&scale_matrix(ui_scale()));
            self.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            let a = 1.0f32;
            self.rrect(0.0, 0.0, 816.0, 728.0, 18.0,
                       color(0.086, 0.086, 0.094, 0.99)); // #161618
            // Sidebar 239 bg #101012 + divider (di bawah titlebar).
            self.rrect(0.0, 32.0, 239.0, 696.0, 0.0,
                       color(0.063, 0.063, 0.071, a));
            self.line(239.0, 32.0, 239.0, 728.0, 1.0,
                      color(1.0, 1.0, 1.0, a * 0.07));
            // Titlebar 32: Notch Island Settings + min/close 40x26.
            self.rrect(0.0, 0.0, 816.0, 32.0, 0.0,
                       color(0.063, 0.063, 0.071, a));
            self.line(0.0, 32.0, 816.0, 32.0, 1.0,
                      color(1.0, 1.0, 1.0, a * 0.07));
            self.txt("Notch Island Settings", 14.0, 8.0, 220.0, 12.5,
                     false, (0.78, 0.78, 0.80), a);
            let (smx, smy) = self.full.settings_mouse;
            for (i, g) in ["—", "×"].iter().enumerate() {
                let bx = 816.0 - 88.0 + i as f32 * 42.0;
                self.pressable(bx, 3.0, 40.0, 26.0, 6.0,
                               (1.0, 1.0, 1.0));
                if smx >= bx && smx <= bx + 40.0 && smy >= 3.0 && smy <= 29.0 {
                    self.rrect(bx, 3.0, 40.0, 26.0, 6.0,
                               color(1.0, 1.0, 1.0, a * 0.10));
                }
                self.txt_c(g, bx, 7.0, 40.0, 14.0, false,
                           (0.78, 0.78, 0.80), a);
            }
            // Brand sidebar: tile kucing + Notch Island/Settings.
            self.rrect(22.0, 54.0, 34.0, 34.0, 10.0, color(0.0, 0.0, 0.0, a));
            self.rrect_stroke(22.0, 54.0, 34.0, 34.0, 10.0,
                              color(1.0, 1.0, 1.0, a * 0.10), 1.0);
            self.cat(39.0, 72.0, 0.72, a);
            self.txt("Notch Island", 66.0, 56.0, 160.0, 16.0, true,
                     (1.0, 1.0, 1.0), a);
            self.txt("Settings", 66.0, 76.0, 160.0, 11.5, false, GREY, a);
            // 18 menu tanpa scroll, stride kompres 34, ikon 28 r7.
            for (i, (name, glyph, c, _)) in SETTINGS_MENUS.iter().enumerate() {
                let ry = 104.0 + i as f32 * 34.0;
                self.pressable(14.0, ry, 211.0, 32.0, 9.0, *c);
                let hover = smx >= 14.0 && smx <= 225.0
                    && smy >= ry && smy <= ry + 32.0;
                if i == self.full.settings_menu {
                    self.rrect(14.0, ry, 211.0, 32.0, 9.0,
                               color(0.17, 0.17, 0.18, a)); // #2c2c2e
                } else if hover {
                    self.rrect(14.0, ry, 211.0, 32.0, 9.0,
                               color(1.0, 1.0, 1.0, a * 0.06));
                }
                self.rrect(22.0, ry + 2.0, 28.0, 28.0, 7.0,
                           color(c.0, c.1, c.2, a));
                self.txt_c(glyph, 22.0, ry + 8.0, 28.0, 14.0, true,
                           (1.0, 1.0, 1.0), a);
                self.txt(name, 60.0, ry + 8.0, 160.0, 14.0,
                         i == self.full.settings_menu,
                         (0.91, 0.91, 0.93), a);
            }
            // Konten: judul 24 + deskripsi menu preview.
            let menu = self.full.settings_menu;
            self.txt(SETTINGS_MENUS[menu].0, 263.0, 52.0, 460.0, 24.0, true,
                     (1.0, 1.0, 1.0), a);
            self.txt(SETTINGS_MENUS[menu].3, 263.0, 84.0, 500.0, 13.0,
                     false, GREY, a);
            let rows = settings_rows(menu, &backup_dir_path(&self.full.value("backupDir")).to_string_lossy());
            // Scroll tidak boleh offside: clamp ke tinggi konten
            // menu ini (menu pendek tidak bisa scroll sampai
            // kosong), dan baris di-clip ke area konten supaya
            // tidak naik menimpa judul/deskripsi/titlebar atau
            // keluar tepi bawah window.
            let content_h: f32 = rows.iter().map(|row| match row {
                Row::Cycle(_, key, options) => self.chooser_height(key, options),
                Row::Toggle(_, desc, _) => self.toggle_row_height(desc),
                Row::Seg(..) => 72.0,
                Row::Action(..) => 52.0,
                Row::AiProvider => 96.0,
                Row::AiModel => 176.0,
                Row::AiKey => 116.0,
                Row::Update => self.update_card_height(),
                Row::Info(text) => self.wrap_height(text, 460.0, 13.0, false) + 38.0,
                Row::InfoDyn(text) => self.wrap_height(text, 460.0, 13.0, false) + 38.0,
            }).sum();
            let max_scroll = (118.0 + content_h - 712.0).max(0.0);
            self.full.settings_scroll =
                self.full.settings_scroll.clamp(0.0, max_scroll);
            self.rt.PushAxisAlignedClip(
                &rect(263.0, 108.0, 500.0, 712.0 - 108.0),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let mut ry = 118.0 - self.full.settings_scroll;
            for row in &rows {
                match row {
                    Row::Toggle(label, desc, key) => {
                        // Kartu 263..763, toggle berakhir 743:
                        // margin kanan 53px dari tepi window 816,
                        // tidak kepotong di scaling 125% (v0.4.2).
                        let th = self.toggle_row_height(desc) - 10.0;
                        self.rrect(263.0, ry, 500.0, th, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.txt(label, 283.0, ry + 9.0, 392.0, 15.0, true,
                                 (1.0, 1.0, 1.0), a);
                        self.text_wrap(desc, 283.0, ry + 33.0, 392.0, 12.5,
                                       false, color(GREY.0, GREY.1, GREY.2, a));
                        let on = self.full.on(key);
                        // Switch: knob geser halus (toggle_knob).
                        let (knob_x, prog) = self.toggle_knob(
                            key, 743.0 - 37.0, 743.0 - 15.0, on);
                        self.rrect(743.0 - 52.0, ry + (th - 30.0) / 2.0, 52.0, 30.0, 15.0,
                                   color(0.30 + (0.19 - 0.30) * prog,
                                         0.30 + (0.82 - 0.30) * prog,
                                         0.32 + (0.35 - 0.32) * prog, a));
                        self.circle(knob_x, ry + th / 2.0, 12.0,
                                    color(1.0, 1.0, 1.0, a), true);
                        ry += th + 10.0;
                    }
                    Row::Cycle(label, key, options) => {
                        // Chooser: label di atas, semua pilihan
                        // kelihatan di bawah (segmented pill wrap,
                        // warna jadi swatch ring+centang+nama).
                        let h = self.chooser_height(key, options) - 10.0;
                        self.rrect(263.0, ry, 500.0, h, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.txt(label, 283.0, ry + 9.0, 460.0, 15.0, true,
                                 (1.0, 1.0, 1.0), a);
                        let cur = self.full.value(key);
                        let cur = if cur.is_empty() { options[0].to_string() } else { cur };
                        for (i, (ox, oy, ow)) in self.chooser_layout(key, options).iter().enumerate() {
                            let val = options[i];
                            let lab = chooser_label(key, val);
                            let x = 283.0 + ox;
                            let y = ry + 34.0 + oy;
                            self.pressable(x, y, *ow,
                                           if swatch_color(key, val).is_some() { 50.0 } else { 30.0 },
                                           9.0, (1.0, 1.0, 1.0));
                            if let Some(c) = swatch_color(key, val) {
                                let cx = x + ow / 2.0;
                                if val == cur {
                                    self.circle(cx, y + 15.0, 17.0,
                                                color(1.0,1.0,1.0,a), false);
                                }
                                self.circle(cx, y + 15.0, 14.0,
                                            color(c.0,c.1,c.2,a), true);
                                if val == cur {
                                    self.txt_c("\u{2713}", cx - 10.0, y + 7.0, 20.0, 13.0,
                                               true, (0.0,0.0,0.0), a);
                                }
                                self.txt_c(&lab, x, y + 34.0, *ow, 11.0, val == cur,
                                           if val == cur { (1.0,1.0,1.0) } else { GREY }, a);
                            } else {
                                self.rrect(x, y, *ow, 30.0, 9.0,
                                           if val == cur { color(0.39,0.39,0.40,a) }
                                           else { color(0.17,0.17,0.18,a) });
                                self.txt_c(&lab, x, y + 8.0, *ow, 12.5, val == cur,
                                           if val == cur { (1.0,1.0,1.0) }
                                           else { (0.78,0.78,0.80) }, a);
                            }
                        }
                        ry += h + 10.0;
                    }
                    Row::Seg(label, desc, key, options) => {
                        self.rrect(263.0, ry, 500.0, 62.0, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        // Segmented preview: bg #2c2c2e r9 pad3,
                        // tombol 12.5px pad 5x10 r7, aktif #636366.
                        let cur = self.full.value(key);
                        let widths: Vec<f32> = options.iter()
                            .map(|(_, l)| self.measure_text(l, 12.5, false) + 20.0)
                            .collect();
                        let seg_w: f32 = widths.iter().sum::<f32>()
                            + 2.0 * (options.len() - 1) as f32 + 6.0;
                        let seg_x = 743.0 - seg_w;
                        let lab_w = (seg_x - 283.0 - 14.0).max(60.0);
                        self.txt(label, 283.0, ry + 9.0, lab_w, 15.0, true,
                                 (1.0, 1.0, 1.0), a);
                        self.text_wrap(desc, 283.0, ry + 31.0, lab_w, 11.5, false,
                                       color(GREY.0, GREY.1, GREY.2, a));
                        self.rrect(seg_x, ry + 16.0, seg_w, 30.0, 9.0,
                                   color(0.17, 0.17, 0.18, a));
                        let mut bx = seg_x + 3.0;
                        for (i, (val, lab)) in options.iter().enumerate() {
                            let bw = widths[i];
                            self.pressable(bx, ry + 19.0, bw, 24.0, 7.0,
                                           (1.0, 1.0, 1.0));
                            if *val == cur {
                                self.rrect(bx, ry + 19.0, bw, 24.0, 7.0,
                                           color(0.39, 0.39, 0.40, a));
                            }
                            self.txt_c(lab, bx, ry + 24.0, bw, 12.5, false,
                                       if *val == cur { (1.0, 1.0, 1.0) }
                                       else { (0.78, 0.78, 0.80) }, a);
                            bx += bw + 2.0;
                        }
                        ry += 72.0;
                    }
                    Row::AiProvider => {
                        self.rrect(263.0, ry, 500.0, 86.0, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.txt("Provider", 283.0, ry + 9.0, 460.0, 15.0, true,
                                 (1.0, 1.0, 1.0), a);
                        let pw = (460.0 - 24.0) / 4.0;
                        for (i, name) in PROVIDERS.iter().enumerate() {
                            let px = 283.0 + i as f32 * (pw + 8.0);
                            let sel = i == self.full.ai_provider;
                            self.rrect(px, ry + 36.0, pw, 36.0, 12.0,
                                       color(0.14, 0.14, 0.15, a));
                            if sel {
                                self.rrect_stroke(px, ry + 36.0, pw, 36.0, 12.0,
                                                  color(1.0, 0.76, 0.20, a), 1.8);
                            }
                            self.txt_c(name, px, ry + 46.0, pw, 13.5, sel,
                                       (1.0, 1.0, 1.0), a);
                        }
                        ry += 96.0;
                    }
                    Row::AiModel => {
                        self.rrect(263.0, ry, 500.0, 166.0, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.txt("Model", 283.0, ry + 9.0, 200.0, 15.0, true,
                                 (1.0, 1.0, 1.0), a);
                        self.input_box_r(&self.full.ai_model.clone(),
                                         "Custom model", "ai_model",
                                         503.0, ry + 4.0, 240.0, 26.0, 9.0, a);
                        for (i, m) in MODELS[self.full.ai_provider].iter().enumerate() {
                            let my = ry + 40.0 + i as f32 * 40.0;
                            let sel = self.full.ai_model == *m;
                            self.rrect(283.0, my, 460.0, 34.0, 11.0,
                                       if sel { color(0.17, 0.17, 0.18, a) }
                                       else { color(0.12, 0.12, 0.13, a) });
                            self.txt(m, 297.0, my + 9.0, 400.0, 13.5, sel,
                                     (1.0, 1.0, 1.0), a);
                            if sel {
                                self.txt_c("✓", 707.0, my + 8.0, 24.0, 15.0,
                                           true, (1.0, 0.76, 0.20), a);
                            }
                        }
                        ry += 176.0;
                    }
                    Row::AiKey => {
                        self.rrect(263.0, ry, 500.0, 106.0, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.txt("API key", 283.0, ry + 9.0, 460.0, 15.0, true,
                                 (1.0, 1.0, 1.0), a);
                        let key_shown = if self.full.focus == "ai_key" {
                            self.full.ai_key.clone()
                        } else if self.full.ai_key.is_empty() {
                            String::new()
                        } else {
                            "••••••••".into()
                        };
                        self.input_box_r(&key_shown, "Paste your API key",
                                         "ai_key", 283.0, ry + 36.0,
                                         356.0, 36.0, 11.0, a);
                        self.btn("Save", 651.0, ry + 36.0, 92.0, 36.0,
                                 (1.0, 0.76, 0.20), (0.05, 0.05, 0.05), a);
                        self.txt("Stored only on this PC. Never enters backups.",
                                 283.0, ry + 82.0, 460.0, 11.5, false, GREY, a);
                        ry += 116.0;
                    }
                    Row::Update => {
                        let h = self.update_card_height() - 10.0;
                        self.rrect(263.0, ry, 500.0, h, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.txt("Software update", 283.0, ry + 12.0,
                                 260.0, 15.0, true, (1.0, 1.0, 1.0), a);
                        self.txt_r(&format!("Current v{}", crate::VERSION),
                                   543.0, ry + 13.0, 200.0, 12.5, false,
                                   GREY, a);
                        let mut cy = ry + 38.0;
                        let status_text = self.update_status_display();
                        let status_h = self.wrap_height(
                            &status_text, 460.0, 12.5, false);
                        self.text_wrap(&status_text,
                                       283.0, cy, 460.0, 12.5, false,
                                       color(0.88, 0.88, 0.90, a));
                        cy += status_h + 4.0;
                        let last = self.full.value("updateLastCheckedDisplay");
                        self.txt(&if last.is_empty() {
                                     "Last checked: never".to_string()
                                 } else {
                                     format!("Last checked: {last}")
                                 },
                                 283.0, cy, 460.0, 11.5, false, GREY, a);
                        cy += 22.0;
                        if let Some(rel) = self.full.update_release.clone() {
                            if crate::update::is_newer(&rel.version,
                                                       crate::VERSION) {
                                self.txt(&format!("Notch Island v{} is available",
                                                  rel.version),
                                         283.0, cy, 460.0, 13.5, true,
                                         (0.35, 0.75, 1.0), a);
                                cy += 22.0;
                                let notes = update_notes_short(&rel.notes);
                                if !notes.is_empty() {
                                    let nh = self.wrap_height(
                                        &notes, 460.0, 12.0, false);
                                    self.text_wrap(&notes, 283.0, cy,
                                                   460.0, 12.0, false,
                                                   color(GREY.0, GREY.1,
                                                         GREY.2, a));
                                    cy += nh + 6.0;
                                }
                            }
                        }
                        if self.full.update_downloading {
                            let pct = if self.full.update_progress >= 0.0 {
                                format!("{}%",
                                        (self.full.update_progress * 100.0)
                                            .round() as i32)
                            } else {
                                "…".to_string()
                            };
                            self.rrect(283.0, cy + 4.0, 400.0, 8.0, 4.0,
                                       color(1.0, 1.0, 1.0, a * 0.12));
                            if self.full.update_progress > 0.0 {
                                self.rrect(283.0, cy + 4.0,
                                           (400.0 * self.full.update_progress
                                               .clamp(0.0, 1.0)).max(8.0),
                                           8.0, 4.0,
                                           color(0.04, 0.52, 1.0, a));
                            }
                            self.txt_r(&pct, 691.0, cy, 52.0, 12.5,
                                       true, (1.0, 1.0, 1.0), a);
                            cy += 26.0;
                        }
                        for (action, label, r, primary) in
                            self.update_buttons(ry) {
                            let _ = action;
                            self.btn(&label, r.0, r.1, r.2, r.3,
                                     if primary {
                                         (0.04, 0.52, 1.0)
                                     } else {
                                         (0.20, 0.20, 0.22)
                                     },
                                     (1.0, 1.0, 1.0), a);
                        }
                        let _ = cy;
                        ry += h + 10.0;
                    }
                    Row::Action(label, _) => {
                        self.btn(label, 263.0, ry, 260.0, 40.0,
                                 (0.20, 0.20, 0.22), (1.0, 1.0, 1.0), a);
                        ry += 52.0;
                    }
                    Row::InfoDyn(text) => {
                        let h = self.wrap_height(text, 460.0, 13.0, false) + 28.0;
                        self.rrect(263.0, ry, 500.0, h, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.text_wrap(text, 283.0, ry + 14.0, 460.0, 13.0, false,
                                       color(0.85, 0.85, 0.87, a));
                        ry += h + 10.0;
                    }
                    Row::Info(text) => {
                        let h = self.wrap_height(text, 460.0, 13.0, false) + 28.0;
                        self.rrect(263.0, ry, 500.0, h, 16.0,
                                   color(1.0, 1.0, 1.0, 0.05));
                        self.text_wrap(text, 283.0, ry + 14.0, 460.0, 13.0, false,
                                       color(0.85, 0.85, 0.87, a));
                        ry += h + 10.0;
                    }
                }
            }
            self.rt.PopAxisAlignedClip();
            self.draw_press_ring(1);
            let _ = self.rt.EndDraw(None, None);
            // Alpha paksa area settings (layered)
            if !self.bits.is_null() {
                let px = std::slice::from_raw_parts_mut(
                    self.bits, (self.dib_w * self.dib_h) as usize);
                for yy in 0..settings_phys_h().min(self.dib_h) as usize {
                    for xx in 0..settings_phys_w().min(self.dib_w) as usize {
                        let p = &mut px[yy * self.dib_w as usize + xx];
                        if *p >> 24 == 0 {
                            *p |= 0xF8 << 24;
                        }
                    }
                }
            }
            let screen = GetDC(None);
            let mut dst = POINT { x: 0, y: 0 };
            let mut src = POINT { x: 0, y: 0 };
            let mut size = SIZE { cx: settings_phys_w(), cy: settings_phys_h() };
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            dst.x = wr.left;
            dst.y = wr.top;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8, BlendFlags: 0,
                SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(hwnd, Some(screen), Some(&mut dst),
                Some(&mut size), Some(self.mem_dc), Some(&mut src),
                COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(None, screen);
        }
    }

    pub fn settings_click(&mut self, cx: f32, cy: f32) {
        // Minimize / close 40x26 di titlebar 32.
        if cy >= 3.0 && cy <= 29.0 && cx >= 816.0 - 46.0 && cx <= 816.0 - 6.0 {
            let hwnd = HWND(self.full.settings_hwnd as *mut std::ffi::c_void);
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            self.full.settings_hwnd = 0;
            SETTINGS_HWND.with(|c| c.set(0));
            return;
        }
        if cy >= 3.0 && cy <= 29.0 && cx >= 816.0 - 88.0 && cx <= 816.0 - 48.0 {
            let hwnd = HWND(self.full.settings_hwnd as *mut std::ffi::c_void);
            unsafe {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            return;
        }
        if cx < 239.0 && cy >= 104.0 {
            let idx = ((cy - 104.0) / 34.0) as usize;
            if idx < SETTINGS_MENUS.len() {
                self.full.settings_menu = idx;
                self.full.settings_scroll = 0.0;
            }
            return;
        }
        // Area konten ter-clip 263..763 x 108..712: baris yang
        // sedang ter-scroll keluar area itu tidak bisa diklik.
        if cx < 263.0 || cx > 763.0 || cy < 108.0 || cy > 712.0 {
            return;
        }
        let rows = settings_rows(self.full.settings_menu, &backup_dir_path(&self.full.value("backupDir")).to_string_lossy());
        let mut ry = 118.0 - self.full.settings_scroll;
        for row in &rows {
            match row {
                Row::Toggle(_, desc, key) => {
                    let th = self.toggle_row_height(desc) - 10.0;
                    if hit(cx, cy, 263.0, ry, 500.0, th) {
                        let now = !self.full.on(key);
                        self.full.set.insert(key.to_string(), now);
                        self.full.toggle_anim = Some((
                            Self::toggle_key_hash(key), now_tick(), now));
                        self.full.save();
                        self.apply_setting(key, now);
                        return;
                    }
                    ry += th + 10.0;
                }
                Row::Cycle(_, key, options) => {
                    for (i, (ox, oy, ow)) in self.chooser_layout(key, options).iter().enumerate() {
                        let hh = if swatch_color(key, options[i]).is_some() { 50.0 } else { 30.0 };
                        if hit(cx, cy, 283.0 + ox, ry + 34.0 + oy, *ow, hh) {
                            let next = options[i];
                            self.full.val.insert(key.to_string(), next.to_string());
                            if *key == "prayerCity" || *key == "prayerLocation" {
                                self.full.prayer.clear();
                                self.full.prayer_at = 0;
                            }
                            if *key == "todoDefaultView" {
                                self.full.todo_week = next == "week";
                            }
                            self.full.save();
                            self.full.needs_draw = true;
                            return;
                        }
                    }
                    ry += self.chooser_height(key, options);
                }
                Row::Seg(_, _, key, options) => {
                    let widths: Vec<f32> = options.iter()
                        .map(|(_, l)| self.measure_text(l, 12.5, false) + 20.0)
                        .collect();
                    let seg_w: f32 = widths.iter().sum::<f32>()
                        + 2.0 * (options.len() - 1) as f32 + 6.0;
                    let mut bx = 743.0 - seg_w + 3.0;
                    for (i, (val, _)) in options.iter().enumerate() {
                        if hit(cx, cy, bx, ry + 16.0, widths[i], 30.0) {
                            self.full.val.insert(key.to_string(),
                                                 val.to_string());
                            self.full.save();
                            self.full.needs_draw = true;
                            return;
                        }
                        bx += widths[i] + 2.0;
                    }
                    ry += 72.0;
                }
                Row::AiProvider => {
                    let pw = (460.0 - 24.0) / 4.0;
                    for i in 0..4 {
                        if hit(cx, cy, 283.0 + i as f32 * (pw + 8.0),
                               ry + 36.0, pw, 36.0) {
                            if self.full.ai_provider != i {
                                self.full.ai_provider = i;
                                self.full.ai_model = DEFAULT_MODELS[i].into();
                            }
                            self.full.save();
                            return;
                        }
                    }
                    ry += 96.0;
                }
                Row::AiModel => {
                    if hit(cx, cy, 503.0, ry + 4.0, 240.0, 26.0) {
                        self.full.focus = "ai_model";
                        return;
                    }
                    for (i, m) in MODELS[self.full.ai_provider].iter().enumerate() {
                        if hit(cx, cy, 283.0, ry + 40.0 + i as f32 * 40.0,
                               460.0, 34.0) {
                            self.full.ai_model = m.to_string();
                            self.full.save();
                            return;
                        }
                    }
                    ry += 176.0;
                }
                Row::AiKey => {
                    if hit(cx, cy, 283.0, ry + 36.0, 356.0, 36.0) {
                        self.full.focus = "ai_key";
                        return;
                    }
                    if hit(cx, cy, 651.0, ry + 36.0, 92.0, 36.0) {
                        self.full.save();
                        self.full.focus = "";
                        return;
                    }
                    ry += 116.0;
                }
                Row::Update => {
                    for (action, _, r, _) in self.update_buttons(ry) {
                        if hit(cx, cy, r.0, r.1, r.2, r.3) {
                            self.update_action(action);
                            return;
                        }
                    }
                    ry += self.update_card_height();
                }
                Row::Action(_, action) => {
                    if hit(cx, cy, 263.0, ry, 260.0, 40.0) {
                        self.settings_action(action);
                        return;
                    }
                    ry += 52.0;
                }
                Row::Info(text) => {
                    ry += self.wrap_height(text, 460.0, 13.0, false) + 38.0;
                }
                Row::InfoDyn(text) => {
                    ry += self.wrap_height(text, 460.0, 13.0, false) + 38.0;
                }
            }
        }
    }

    fn apply_setting(&mut self, key: &str, on: bool) {
        if key == "autoUpdate" && on {
            // Baru dinyalakan: cek sebentar lagi, bukan
            // menunggu jadwal harian berikutnya.
            self.full.update_next_check = now_tick() + 3_000;
        }
        if key == "autostart" {
            set_autostart(on);
        }
        if key == "clipboardCapture" && on {
            self.full.last_clip = clip_get().unwrap_or_default();
        }
        // Toggle HUD dinyalakan: baseline di-reset ke status
        // sekarang supaya event colok/cabut / connect berikutnya
        // pasti terdeteksi (bukan baseline basi dari sebelum
        // toggle menyala).
        if key == "batteryToast" && on {
            self.charge_stable = Some(battery().1);
            self.charge_pending = None;
            self.charge_queue = None;
        }
        if on && key == "hudVolume" { self.full.last_vol = -1.0; }
        if on && key == "hudBrightness" { self.full.last_bright = -1; self.full.last_bright_ddc = -1; self.full.last_bright_lcd = -1; self.full.last_bright_wmi = -1; self.full.bright_poll_at = 0; }
        if on && key == "hudLanguage" { self.full.last_lang = 0; }
        if on && key == "hudWifi" { self.full.last_wifi.clear(); }
        if on && key == "hudCaps" {
            self.full.caps = unsafe { GetKeyState(0x14) } & 1 != 0;
        }
        if key == "deviceToast" && on {
            self.known_devices = None;
            self.pending_devices.clear();
        }
    }
    fn settings_action(&mut self, action: &str) {
        match action {
            // Tes animasi HUD dari Settings: antre toast yang
            // sama seperti event asli (tampil di pill idle,
            // tidak perlu toggle menyala) supaya jalur
            // deteksi vs tampilan bisa dibedakan saat debug.
            "testHud" => {
                let v = volume_get().unwrap_or(0.59);
                self.queue_hud(format!("Volume {}%", (v * 100.0) as i32), v);
            }
            "testBrightness" => {
                // Bukti di PC: nilai terbaca tiga sumber +
                // HUD pill dengan nilai tampil (WMI didahulukan).
                // Baca langsung (bukan atomic thread) supaya tes
                // jalan walau toggle off.
                use std::sync::atomic::Ordering;
                BRIGHT_WATCH.store(true, Ordering::Relaxed);
                ensure_bright_thread();
                let (ddc, lcd) = brightness_diag();
                let wmi = BrightWmi::connect().and_then(|x| x.read());
                let fmt = |v: Option<i32>| v.map(|x| format!("{x}%"))
                    .unwrap_or_else(|| "not readable".into());
                self.toast("Brightness read",
                    &format!("WMI {} \u{b7} LCD {} \u{b7} DDC {} \u{b7} toggle {}",
                        fmt(wmi), fmt(lcd), fmt(ddc),
                        if self.full.on("hudBrightness") { "on" } else { "off" }));
                if let Some(b) = wmi.or(lcd).or(ddc) {
                    self.queue_hud(format!("Brightness {b}%"), b as f32 / 100.0);
                }
            }
            "testCharge" => {
                self.charge_queue = Some(battery().1);
            }
            "testDevice" => {
                self.device_queue.push(
                    ("Test device".into(), "usb", true));
            }
            "clearHistory" => {
                self.history.clear();
                save_history(&self.history);
            }
            "clearAi" => self.full.ai_msgs.clear(),
            "resetWater" => {
                self.water_ml = 0;
                save_state(self.water_ml, &self.todos);
            }
            "clearShelf" => {
                self.full.shelf.clear();
                self.full.save();
            }
            "clearClip" => {
                self.full.clip.clear();
                self.full.save();
            }
            "chooseBackupDir" => {
                if let Some(dir) = pick_folder() {
                    self.full.val.insert("backupDir".into(), dir.clone());
                    self.full.save();
                    self.toast("Backup folder set", &dir);
                }
            }
            "defaultBackupDir" => {
                self.full.val.insert("backupDir".into(), String::new());
                self.full.save();
                self.toast("Backup folder reset",
                           "Documents\\Notch Island Backups.");
            }
            "backupNow" => {
                self.write_backup();
                let dir = backup_dir_path(&self.full.value("backupDir"));
                self.toast("Backup done",
                           &format!("Saved to {}.", dir.to_string_lossy()));
            }
            "restoreBackup" => self.restore_backup(),
            "exit" => unsafe {
                let main = HWND(self.main_hwnd as *mut std::ffi::c_void);
                let _ = DestroyWindow(main);
            },
            _ => {}
        }
        self.full.needs_draw = true;
    }

    pub fn tray_menu(&mut self, hwnd: HWND) {
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            if let Ok(menu) = CreatePopupMenu() {
                let _ = AppendMenuW(menu, MF_STRING, 1, w!("Settings…"));
                let _ = AppendMenuW(menu, MF_STRING, 2, w!("All pages"));
                let _ = AppendMenuW(menu, MF_STRING, 3, w!("Ask AI"));
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                let _ = AppendMenuW(menu, MF_STRING, 4, w!("About Notch Island"));
                let _ = AppendMenuW(menu, MF_STRING, 5, w!("Exit Notch Island"));
                let _ = SetForegroundWindow(hwnd);
                let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                         pt.x, pt.y, None, hwnd, None);
                let _ = DestroyMenu(menu);
                match cmd.0 {
                    1 => self.open_settings(),
                    2 => {
                                self.full.all_open = true;
                    }
                    3 => {
                                self.goto(5);
                    }
                    4 => {
                        self.full.settings_menu = 17;
                        self.open_settings();
                    }
                    5 => {
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
            }
        }
    }
}

pub fn set_autostart(on: bool) {
    // HKCU Run key lewat reg.exe (tanpa feature registry tambahan)
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut cmd = std::process::Command::new("reg");
    if on {
        cmd.args(["add", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                  "/v", "NotchNative", "/t", "REG_SZ", "/d", &exe, "/f"]);
    } else {
        cmd.args(["delete", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                  "/v", "NotchNative", "/f"]);
    }
    let _ = cmd.output();
}

pub unsafe fn settings_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // WM_DPICHANGED: skala universal dihitung ulang dari
        // monitor/DPI baru (apply_ui_scale me-resize Settings
        // ini juga); posisi saran sistem dipakai sebagai awal.
        0x02E0 => {
            let suggested = &*(lp.0 as *const RECT);
            let (sx, sy) = (suggested.left, suggested.top);
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let main = HWND(st.main_hwnd as *mut std::ffi::c_void);
                        st.apply_ui_scale(main);
                        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST),
                                             sx, sy, settings_phys_w(),
                                             settings_phys_h(),
                                             SWP_NOACTIVATE | SWP_NOZORDER);
                        st.draw_settings(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            // Fisik -> logis 816x728 (skala universal).
            let cx = (lp.0 & 0xFFFF) as i16 as f32 / ui_scale();
            let cy = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / ui_scale();
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    if cy < 32.0 && cx < 816.0 - 88.0 {
                        // Drag titlebar
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let mut wr = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut wr);
                        st.full.settings_drag =
                            Some((pt.x - wr.left, pt.y - wr.top, wr.left, wr.top));
                        let _ = SetCapture(hwnd);
                    } else {
                        let focus_before = st.full.focus;
                        let (page_before, all_before, menu_before) =
                            (st.page, st.full.all_open, st.full.settings_menu);
                        st.settings_click(cx, cy);
                        if st.full.settings_hwnd != 0 {
                            // Animasi tekan Settings (toggle/chip/
                            // segmented/sidebar/action); input
                            // API key/model tanpa ripple.
                            if !(st.full.focus != focus_before
                                && !st.full.focus.is_empty()) {
                                st.trigger_press(1, cx, cy, page_before,
                                                 all_before, menu_before);
                            }
                            st.draw_settings(hwnd);
                        }
                    }
                }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    let (mx2, my2) = ((lp.0 & 0xFFFF) as i16 as f32 / ui_scale(),
                                      ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / ui_scale());
                    if st.full.settings_mouse != (mx2, my2) {
                        st.full.settings_mouse = (mx2, my2);
                        if st.full.settings_drag.is_none() {
                            st.draw_settings(hwnd);
                        }
                    }
                    if let Some((ox, oy, _, _)) = st.full.settings_drag {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST),
                            pt.x - ox, pt.y - oy, settings_phys_w(),
                            settings_phys_h(), SWP_NOACTIVATE);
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
                    st.full.settings_drag = None;
                }
                }
            });
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_CHAR | WM_KEYDOWN => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    if msg == WM_CHAR {
                        st.full_char(wp.0 as u32);
                    } else {
                        st.full_key(wp.0);
                    }
                    st.draw_settings(hwnd);
                }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.full.settings_scroll =
                        (st.full.settings_scroll - delta / 120.0 * 56.0).clamp(0.0, 600.0);
                    st.draw_settings(hwnd);
                }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.full.settings_hwnd = 0;
                    SETTINGS_HWND.with(|c| c.set(0));
                }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl State {
    pub fn widget_card(&mut self, kind: &str, x: f32, y: f32, w: f32, h: f32, a: f32) {
        match kind {
            "weather" => self.weather_card(x, y, w, h, a),
            "week" => self.week_card(x, y, w, h, a, true),
            _ => {
                self.card(x, y, w, h, a);
                let (title, big, sub) = match kind {
                    "prayer" => {
                        let (name, time, cd, _, _, _) = self.next_prayer();
                        ("Next prayer", name, format!("{time} · {cd}"))
                    }
                    "water" => {
                        let goal: u32 = self.full.value("waterGoal")
                            .parse().unwrap_or(1500);
                        ("Water", format!("{:.1} L", self.water_ml as f32 / 1000.0),
                         format!("{}% of {:.1} L",
                                 self.water_ml * 100 / goal.max(1),
                                 goal as f32 / 1000.0))
                    }
                    "focus" => ("Focus today", self.pomo_sessions.to_string(),
                                "sessions done".into()),
                    "battery" => {
                        let (pct, charging) = battery();
                        ("Battery",
                         pct.map(|p| format!("{p}%")).unwrap_or("—".into()),
                         if charging { "Charging".into() } else { "On battery".into() })
                    }
                    "moon" => {
                        let (y, m, d, _, _) = today_ymd();
                        let age = (days_from_civil(y, m, d) as f64 - 10957.0)
                            .rem_euclid(29.53);
                        let illum = ((1.0 - (age / 29.53 * std::f64::consts::TAU).cos())
                            / 2.0 * 100.0) as i32;
                        let phase = match age {
                            a if a < 1.8 => "New moon",
                            a if a < 5.5 => "Waxing crescent",
                            a if a < 9.2 => "First quarter",
                            a if a < 12.9 => "Waxing gibbous",
                            a if a < 16.6 => "Full moon",
                            a if a < 20.3 => "Waning gibbous",
                            a if a < 24.0 => "Last quarter",
                            _ => "Waning crescent",
                        };
                        ("Moon", "🌙".into(), format!("{phase} · {illum}% illuminated"))
                    }
                    "countdown" => {
                        let label = self.full.value("countdownLabel");
                        let date = self.full.value("countdownDate");
                        let parts: Vec<i64> = date.split('-')
                            .filter_map(|p| p.parse().ok()).collect();
                        let days = if parts.len() == 3 {
                            let (y, m, d, _, _) = today_ymd();
                            days_from_civil(parts[0], parts[1], parts[2])
                                - days_from_civil(y, m, d)
                        } else { 0 };
                        ("Countdown", format!("{days}"),
                         format!("days to {label} · {date}"))
                    }
                    "world" => {
                        let (_, _, _, hh, mm) = today_ymd();
                        ("World clock",
                         format!("Jakarta {:02}:{:02}", hh, mm),
                         format!("Tokyo {:02}:{:02}", (hh + 2) % 24, mm))
                    }
                    _ => ("Widgets", "—".into(), String::new()),
                };
                self.txt(title, x + 16.0, y + 14.0, w - 32.0, 13.0, true, GREY, a);
                self.txt(&truncate(&big, 18), x + 16.0, y + 40.0, w - 32.0,
                         34.0, true, (1.0, 1.0, 1.0), a);
                self.txt(&truncate(&sub, 36), x + 16.0, y + 86.0, w - 32.0,
                         13.0, false, (0.78, 0.78, 0.80), a);
                if kind == "water" {
                    let goal: u32 = self.full.value("waterGoal")
                        .parse().unwrap_or(1500);
                    let f = (self.water_ml as f32 / goal.max(1) as f32).clamp(0.0, 1.0);
                    self.rrect(x + 16.0, y + h - 34.0, w - 32.0, 7.0, 3.5,
                               color(0.25, 0.25, 0.27, a));
                    if f > 0.0 {
                        self.rrect(x + 16.0, y + h - 34.0,
                                   ((w - 32.0) * f).max(7.0), 7.0, 3.5,
                                   page_color(2, a));
                    }
                }
            }
        }
    }

    pub fn restore_backup(&mut self) {
        let dir = backup_dir_path(&self.full.value("backupDir"));
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .map(|e| e.flatten().map(|x| x.path())
                .filter(|p| p.extension().map(|e| e == "json").unwrap_or(false))
                .collect::<Vec<_>>())
            .unwrap_or_default();
        files.sort();
        let Some(path) = files.last() else {
            self.toast("No backup found", "Back up first, then restore.");
            return;
        };
        let Ok(text) = std::fs::read_to_string(path) else { return };
        if let Some(w) = json_num(&text, "water_ml") {
            self.water_ml = w as u32;
        }
        // Notes: array string setelah "notes":
        if let Some(start) = text.find("\"notes\": [") {
            let rest = &text[start + 10..];
            let mut notes = Vec::new();
            let mut chars = rest.chars().peekable();
            while let Some(c) = chars.next() {
                if c == ']' {
                    break;
                }
                if c == '"' {
                    let mut out = String::new();
                    while let Some(c2) = chars.next() {
                        if c2 == '\\' {
                            match chars.next() {
                                Some('n') => out.push('\n'),
                                Some(other) => out.push(other),
                                None => {}
                            }
                        } else if c2 == '"' {
                            break;
                        } else {
                            out.push(c2);
                        }
                    }
                    notes.push(out);
                }
            }
            if !notes.is_empty() {
                self.full.notes = notes;
                self.full.note_idx = 0;
            }
        }
        // Todos dari backup: {"done": bool, "task": "...", "date": "Y-M-D"}
        if let Some(start) = text.find("\"todos\": [") {
            let rest = &text[start..];
            let mut todos = Vec::new();
            for chunk in rest.split("{\"done\":").skip(1) {
                let done = chunk.trim_start().starts_with("true");
                let Some(task) = json_string(chunk, "task") else { continue };
                let Some(date) = json_string(chunk, "date") else { continue };
                let parts: Vec<i64> = date.split('-')
                    .filter_map(|p| p.parse().ok()).collect();
                if parts.len() == 3 {
                    todos.push((done, task,
                                days_from_civil(parts[0], parts[1], parts[2])));
                }
                if chunk.contains("\"notes\"") { break; }
            }
            if !todos.is_empty() { self.todos = todos; }
        }
        // Settings dari backup (api key tidak pernah masuk).
        if let Some(start) = text.find("\"settings\": {") {
            let rest = &text[start..];
            for part in rest.split(',') {
                let part = part.trim().trim_start_matches('{')
                    .trim_end_matches('}');
                if let Some((k, v)) = part.split_once(':') {
                    let k = k.trim().trim_matches('"');
                    let v = v.trim().trim_matches('"');
                    if let Some(k2) = k.strip_prefix("set_") {
                        self.full.set.insert(k2.into(), v == "1");
                    } else if let Some(k2) = k.strip_prefix("val_") {
                        if !k2.starts_with("update")
                            && k2 != "lastRunVersion" {
                            self.full.val.insert(k2.into(), v.into());
                        }
                    }
                }
                if part.contains("notifications") { break; }
            }
        }
        save_state(self.water_ml, &self.todos);
        self.full.save();
        self.toast("Backup restored",
                   "Water, notes, tasks and settings restored. API key untouched.");
    }
}

/* Dialog file native (lampiran AI / ICS). */
pub fn pick_file(filter: &str) -> Option<String> {
    use windows::Win32::UI::Controls::Dialogs::*;
    use windows::core::PWSTR;
    unsafe {
        let mut buf = vec![0u16; 1024];
        let filter_w: Vec<u16> = filter.encode_utf16().chain([0, 0]).collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            lpstrFilter: PCWSTR(filter_w.as_ptr()),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
            Some(String::from_utf16_lossy(&buf[..len]))
        } else {
            None
        }
    }
}

/* Dialog pilih folder native (folder backup custom). */
pub fn pick_folder() -> Option<String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
        SIGDN_FILESYSPATH,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dlg.SetTitle(w!("Choose backup folder")).ok()?;
        dlg.Show(None).ok()?;
        let item = dlg.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let out = path.to_string().ok();
        CoTaskMemFree(Some(path.as_ptr() as *const std::ffi::c_void));
        out.filter(|v| !v.is_empty())
    }
}

/* Picker multi-file Ask AI (IFileOpenDialog). Filter
   didukung + All files; file tidak didukung tetap masuk
   tray sebagai chip error supaya user melihat alasannya. */
pub fn pick_files_ai(owner: isize) -> Vec<String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT,
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
        SIGDN_FILESYSPATH,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(dlg) = CoCreateInstance::<_, IFileOpenDialog>(
            &FileOpenDialog, None, CLSCTX_INPROC_SERVER) else {
            return Vec::new();
        };
        let names: Vec<Vec<u16>> = [
            "Images, PDF and text",
            "All files",
        ].iter().map(|t| t.encode_utf16().chain(std::iter::once(0)).collect())
            .collect();
        let specs: Vec<Vec<u16>> = [
            "*.png;*.jpg;*.jpeg;*.webp;*.gif;*.pdf;*.txt;*.md;*.markdown;*.csv;*.json;*.log",
            "*.*",
        ].iter().map(|t| t.encode_utf16().chain(std::iter::once(0)).collect())
            .collect();
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(names[0].as_ptr()),
                pszSpec: PCWSTR(specs[0].as_ptr()),
            },
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(names[1].as_ptr()),
                pszSpec: PCWSTR(specs[1].as_ptr()),
            },
        ];
        let _ = dlg.SetFileTypes(&filters);
        if let Ok(opts) = dlg.GetOptions() {
            let _ = dlg.SetOptions(opts | FOS_ALLOWMULTISELECT
                | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST
                | FOS_PATHMUSTEXIST);
        }
        let _ = dlg.SetTitle(w!("Attach files to Ask AI"));
        let owner_hwnd = if owner != 0 {
            Some(HWND(owner as *mut std::ffi::c_void))
        } else {
            None
        };
        if dlg.Show(owner_hwnd).is_err() {
            return Vec::new();
        }
        let Ok(items) = dlg.GetResults() else { return Vec::new() };
        let count = items.GetCount().unwrap_or(0);
        let mut out = Vec::new();
        for i in 0..count {
            if let Ok(item) = items.GetItemAt(i) {
                if let Ok(path) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                    if let Ok(text) = path.to_string() {
                        if !text.is_empty() {
                            out.push(text);
                        }
                    }
                    CoTaskMemFree(Some(path.as_ptr()
                        as *const std::ffi::c_void));
                }
            }
        }
        out
    }
}

impl State {
    pub fn attach_ai(&mut self) {
        if self.full.ai_busy {
            self.toast("Ask AI is sending",
                       "Wait for the reply, then attach more.");
            return;
        }
        let paths = pick_files_ai(self.main_hwnd);
        if paths.is_empty() {
            return;
        }
        self.drop_paths_route(paths, 2);
        self.focus_field("ai");
    }
}
/* ===== Ask AI multi-attachment: persiapan + payload =====
   Worker thread membaca/memvalidasi ulang file (file bisa
   berubah sesudah masuk tray), excerpt teks dibatasi, biner
   di-base64. Error per file membawa id chip penyebabnya. */
pub struct PreparedAttachment {
    pub name: String,
    pub kind: crate::attachments::AttachKind,
    pub text: Option<String>,
    pub mime: Option<&'static str>,
    pub b64: Option<String>,
}

pub fn prepare_attachments(
    atts: &[crate::attachments::AiAttachment], provider: usize)
    -> std::result::Result<Vec<PreparedAttachment>, (Option<u64>, String)> {
    use crate::attachments::*;
    let mut out = Vec::new();
    let mut text_budget = MAX_TEXT_CHARS_TOTAL;
    for att in atts {
        let bytes: Vec<u8> = if let Some(b) = &att.bytes {
            (**b).clone()
        } else if let Some(path) = &att.path {
            std::fs::read(path).map_err(|_| (Some(att.id),
                format!("Could not read {}. It may have moved or been deleted. Attachment kept in the tray.", att.name)))?
        } else {
            return Err((Some(att.id),
                format!("{} has no readable file. Attachment kept in the tray.", att.name)));
        };
        let size = bytes.len() as u64;
        let is_text_name = matches!(att.kind, AttachKind::Text);
        let (kind, error) = classify(
            &att.name, size, &bytes,
            if is_text_name { Some(&bytes) } else { None }, false);
        if let Some(err) = error.or_else(|| provider_error(kind, provider)) {
            return Err((Some(att.id),
                format!("{}: {}. Attachment kept in the tray.", att.name, err)));
        }
        match kind {
            AttachKind::Text => {
                let raw = bytes.strip_prefix(&[0xef, 0xbb, 0xbf])
                    .unwrap_or(&bytes);
                let full = String::from_utf8_lossy(raw).into_owned();
                let take = MAX_TEXT_CHARS_PER_FILE.min(text_budget);
                let excerpt: String = full.chars().take(take).collect();
                let truncated = excerpt.chars().count() < full.chars().count();
                text_budget = text_budget.saturating_sub(excerpt.chars().count());
                let mut text = format!("Attached text file: {}\n\n{}", att.name, excerpt);
                if truncated {
                    text += "\n\n[Text truncated by Notch Island to fit the attachment limit.]";
                }
                out.push(PreparedAttachment {
                    name: att.name.clone(), kind,
                    text: Some(text), mime: None, b64: None,
                });
            }
            AttachKind::Image(mime) => {
                out.push(PreparedAttachment {
                    name: att.name.clone(), kind, text: None,
                    mime: Some(mime), b64: Some(base64(&bytes)),
                });
            }
            AttachKind::Pdf => {
                out.push(PreparedAttachment {
                    name: att.name.clone(), kind, text: None,
                    mime: Some("application/pdf"),
                    b64: Some(base64(&bytes)),
                });
            }
            AttachKind::Unsupported => {
                return Err((Some(att.id),
                    format!("{} is not a supported attachment. It stays in the tray.", att.name)));
            }
        }
    }
    Ok(out)
}

pub fn ai_request_multimodal(
    provider: usize, model: &str, key: &str,
    history: &[(bool, String)], prompt: &str,
    atts: &[PreparedAttachment]) -> std::result::Result<String, String> {
    use crate::attachments::AttachKind;
    if key.contains('\r') || key.contains('\n') {
        return Err("That API key contains a line break. Paste it again without spaces or new lines.".into());
    }
    match provider {
        0 => {
            // Gemini: riwayat teks + turn sekarang (teks +
            // inline_data gambar/PDF). GIF sudah ditandai
            // tidak didukung di tray, tidak sampai sini.
            let mut contents = String::new();
            for (is_user, msg) in history {
                if !contents.is_empty() { contents += ","; }
                contents += &format!(
                    "{{\"role\":\"{}\",\"parts\":[{{\"text\":\"{}\"}}]}}",
                    if *is_user { "user" } else { "model" },
                    json_escape(msg));
            }
            let mut parts = format!("{{\"text\":\"{}\"}}", json_escape(prompt));
            for att in atts {
                if let Some(text) = &att.text {
                    parts += &format!(",{{\"text\":\"{}\"}}",
                                      json_escape(text));
                } else if let (Some(mime), Some(b64)) = (att.mime, &att.b64) {
                    parts += &format!(
                        ",{{\"inline_data\":{{\"mime_type\":\"{mime}\",\"data\":\"{b64}\"}}}}");
                }
            }
            if !contents.is_empty() { contents += ","; }
            contents += &format!(
                "{{\"role\":\"user\",\"parts\":[{parts}]}}");
            let body = format!("{{\"contents\":[{contents}]}}");
            let path = format!("/v1beta/models/{}:generateContent",
                               url_encode(model));
            let headers = format!(
                "Content-Type: application/json\r\nx-goog-api-key: {key}\r\n");
            let json = https_post("generativelanguage.googleapis.com",
                                  &path, &headers, &body)
                .ok_or("Could not reach Gemini. Check your connection. Attachments stay in the tray.")?;
            gemini_text(&json).ok_or_else(|| ai_error(&json, "Gemini"))
        }
        1 => {
            // OpenAI chat completions: teks + image_url data
            // URL. PDF ditandai tidak didukung di tray.
            let mut msgs = String::new();
            for (is_user, msg) in history {
                if !msgs.is_empty() { msgs += ","; }
                msgs += &format!(
                    "{{\"role\":\"{}\",\"content\":\"{}\"}}",
                    if *is_user { "user" } else { "assistant" },
                    json_escape(msg));
            }
            let mut content = format!(
                "{{\"type\":\"text\",\"text\":\"{}\"}}",
                json_escape(prompt));
            for att in atts {
                if let Some(text) = &att.text {
                    content += &format!(
                        ",{{\"type\":\"text\",\"text\":\"{}\"}}",
                        json_escape(text));
                } else if let (Some(mime), Some(b64)) = (att.mime, &att.b64) {
                    content += &format!(
                        ",{{\"type\":\"image_url\",\"image_url\":{{\"url\":\"data:{mime};base64,{b64}\"}}}}");
                }
            }
            if !msgs.is_empty() { msgs += ","; }
            msgs += &format!(
                "{{\"role\":\"user\",\"content\":[{content}]}}");
            let body = format!(
                "{{\"model\":\"{}\",\"messages\":[{msgs}]}}",
                json_escape(model));
            let headers = format!(
                "Content-Type: application/json\r\nAuthorization: Bearer {key}\r\n");
            let json = https_post("api.openai.com", "/v1/chat/completions",
                                  &headers, &body)
                .ok_or("Could not reach OpenAI. Check your connection. Attachments stay in the tray.")?;
            json_string(&json, "content")
                .ok_or_else(|| ai_error(&json, "OpenAI"))
        }
        2 => {
            // Claude: blok image/document base64 + teks.
            let mut msgs = String::new();
            for (is_user, msg) in history {
                if !msgs.is_empty() { msgs += ","; }
                msgs += &format!(
                    "{{\"role\":\"{}\",\"content\":\"{}\"}}",
                    if *is_user { "user" } else { "assistant" },
                    json_escape(msg));
            }
            let mut content = String::new();
            for att in atts {
                if !content.is_empty() { content += ","; }
                match att.kind {
                    AttachKind::Pdf => {
                        if let Some(b64) = &att.b64 {
                            content += &format!(
                                "{{\"type\":\"document\",\"source\":{{\"type\":\"base64\",\"media_type\":\"application/pdf\",\"data\":\"{b64}\"}}}}");
                        }
                    }
                    AttachKind::Image(_) => {
                        if let (Some(mime), Some(b64)) = (att.mime, &att.b64) {
                            content += &format!(
                                "{{\"type\":\"image\",\"source\":{{\"type\":\"base64\",\"media_type\":\"{mime}\",\"data\":\"{b64}\"}}}}");
                        }
                    }
                    _ => {
                        if let Some(text) = &att.text {
                            content += &format!(
                                "{{\"type\":\"text\",\"text\":\"{}\"}}",
                                json_escape(text));
                        }
                    }
                }
            }
            if !content.is_empty() { content += ","; }
            content += &format!(
                "{{\"type\":\"text\",\"text\":\"{}\"}}",
                json_escape(prompt));
            if !msgs.is_empty() { msgs += ","; }
            msgs += &format!(
                "{{\"role\":\"user\",\"content\":[{content}]}}");
            let body = format!(
                "{{\"model\":\"{}\",\"max_tokens\":1024,\"messages\":[{msgs}]}}",
                json_escape(model));
            let headers = format!(
                "Content-Type: application/json\r\nx-api-key: {key}\r\nanthropic-version: 2023-06-01\r\n");
            let json = https_post("api.anthropic.com", "/v1/messages",
                                  &headers, &body)
                .ok_or("Could not reach Claude. Check your connection. Attachments stay in the tray.")?;
            json_string(&json, "text")
                .ok_or_else(|| ai_error(&json, "Claude"))
        }
        _ => {
            // Ollama /api/generate teks saja: lampiran teks
            // digabung ke prompt; gambar/PDF ditandai di tray.
            let mut full_prompt = String::new();
            for (is_user, msg) in history {
                full_prompt += if *is_user { "User: " } else { "Assistant: " };
                full_prompt += msg;
                full_prompt += "\n\n";
            }
            full_prompt += prompt;
            for att in atts {
                if let Some(text) = &att.text {
                    full_prompt += "\n\n";
                    full_prompt += text;
                }
            }
            let body = format!(
                "{{\"model\":\"{}\",\"prompt\":\"{}\",\"stream\":false}}",
                json_escape(model), json_escape(&full_prompt));
            match http_post_local(11434, "/api/generate", &body) {
                Some(json) => json_string(&json, "response")
                    .ok_or_else(|| ai_error(&json, "Ollama")),
                None => Err("Could not reach Ollama at localhost:11434. Is it running? Attachments stay in the tray.".into()),
            }
        }
    }
}

#[cfg(test)]
mod about_update_layout_tests {
    use super::{clamp_display_text, toggle_card_height,
                update_card_metrics, update_notes_short};

    #[test]
    fn long_changelog_buttons_below_text_no_overlap() {
        // Screenshot bug: notes ter-wrap jauh melewati cap lama 86px.
        let status_h = 17.0;
        let notes_h = 150.0;
        let (total, buttons_y) =
            update_card_metrics(status_h, true, notes_h, false);
        let notes_bottom = 38.0 + status_h + 4.0 + 22.0 + 22.0 + notes_h + 6.0;
        assert!(buttons_y >= notes_bottom + 12.0,
                "buttons {buttons_y} must clear notes bottom {notes_bottom}");
        // Kartu berikutnya (Sources) mulai sesudah total; tombol
        // 36px + padding bawah 16 + gap 10 tidak boleh melewatinya.
        assert!(buttons_y + 36.0 + 16.0 + 10.0 <= total);
    }

    #[test]
    fn all_update_states_fit() {
        for (status_h, has_release, notes_h, downloading) in [
            (17.0, false, 0.0, false),   // idle / up to date
            (34.0, false, 0.0, false),   // checking / error panjang
            (17.0, true, 0.0, false),    // available tanpa notes
            (17.0, true, 120.0, false),  // available notes panjang
            (17.0, true, 120.0, true),   // downloading + progress
            (68.0, true, 180.0, true),   // status+notes sangat panjang
            (0.0, false, 0.0, false),
            (f32::NAN, true, f32::INFINITY, true),
        ] {
            let (total, buttons_y) = update_card_metrics(
                status_h, has_release, notes_h, downloading);
            assert!(total.is_finite() && buttons_y.is_finite());
            assert!(buttons_y + 36.0 + 16.0 + 10.0 <= total + 0.01);
            assert!(total >= 150.0);
        }
    }

    #[test]
    fn notes_and_status_are_clamped_with_ellipsis() {
        let long = (0..12).map(|i| format!("- Baris changelog nomor {i} yang cukup panjang untuk membungkus beberapa baris di kartu About"))
            .collect::<Vec<_>>().join("\n");
        let short = update_notes_short(&long);
        assert!(short.chars().count() <= 420);
        assert!(short.lines().count() <= 4);
        let status = clamp_display_text(&"x".repeat(900), 420);
        assert_eq!(status.chars().count(), 420);
        assert!(status.ends_with('…'));
        assert_eq!(clamp_display_text("pendek", 420), "pendek");
    }

    #[test]
    fn toggle_card_grows_for_wrapped_description() {
        assert_eq!(toggle_card_height(17.0), 62.0);
        assert!(toggle_card_height(34.0) > 62.0);
        assert_eq!(toggle_card_height(f32::NAN), 62.0);
    }
}
