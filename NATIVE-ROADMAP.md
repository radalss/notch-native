# Konversi Notch Island WebView2 → Native (bertahap)

Prinsip: versi WebView2 (`radalss/notch-island`) tetap fallback
sampai native setara. Native dibangun per tahap di repo ini,
tiap tahap exe bisa dites Aru di PC sebelum lanjut. Layout/ukuran
mengikuti versi WebView2 yang sudah ACC (panel 494, dock 252,
expand maks 680×364, Notifications 840×520, Settings 816×728).

## Tahap 0 — prototipe shell (selesai)
- Jendela layered transparan Win32 + Direct2D, spring expand/collapse
- Hover polling kursor global, hit-test transparan di luar pill
- RAM ±3–7 MB/proses teramati di PC Aru (WebView2 ±45 MB)

## Tahap 1 — shell harian (tahap ini)
- Single-instance (tidak menumpuk proses), tray menu Exit
- Idle: kucing + jam + baterai asli, equalizer hanya saat musik play
- Header: baterai + tanggal lengkap English + jam
- Music asli (Windows media session): judul/artis, seek drag,
  prev/play/next, slider volume endpoint drag + sinkron
- Dock 4 halaman klik-able, warna aktif per halaman, pin panel
- Pomodoro jalan (start/pause/reset/skip, bunyi selesai)
- Water +250 ml/reset dan Todo centang, persisten di
  `%APPDATA%\NotchNative\state.txt`
- Collapse tanpa bounce (ukuran tidak melewati target idle)
- Belum: album art asli, lirik, halaman lain, settings

## Tahap 2 — Music penuh + notifikasi
- [x] 2a Notifikasi Windows (UserNotificationListener) + pill notif
  inisial app, burst merge, halaman Notifications (history/Undo menyusul)
- [x] 2b Album art asli (WIC decode thumbnail media session) +
  lirik sinkron LRCLIB (WinHTTP native), toggle-only, panel 650,
  klik baris seek, pill lirik idle
- [x] 2c History per app (persisten maks 200) + Undo 8 detik
  (hover pause), ikon app asli (GetLogo, cache per app, fallback
  inisial). Disamakan preview 2026-12-26: panel 560x330, kartu
  per app dibuka inline (banyak sekaligus), "History by app" +
  hitungan, trash per grup, daftar scroll wheel/drag + fade
  bawah, expand 840x520, judul kuning, Undo toast tengah
- [x] HUD volume/Caps (toggle, default off), toast timer/pomo/
  water/prayer; brightness/battery/device toast belum native

## Tahap 3 — halaman sisanya (target: semua seperti preview
## notch-preview__5.html, 17 halaman)
Sudah native: semua 17 halaman (2026-12-26, build full sesuai
preview notch-preview__5.html atas ACC Aru "build semuanya").
- [x] Dock scroll + label hover + All-pages grid (17 tile),
  Settings pinned kanan; swipe dua jari = wheel horizontal dock
- [x] Expand 680x364 halaman yang sudah native (Music,
  Pomodoro, Water, TodoList; Notifications 840x520), tombol
  expand kanan atas semua halaman, klik lagi/Esc collapse
  panel tetap terbuka (mockup ACC 2026-12-26)
- [x] Widgets (cuaca Open-Meteo, minggu ini, kartu alternatif),
  Prayer (Aladhan Kemenag, arc realtime), Today, Timer, Calendar
  ICS URL + file
- [x] Shelf drag-drop file (klik buka; drag-out belum), Clipboard
  history pin/search (capture default off), Notes lokal, Translate
  (AI key / MyMemory), OCR paste/drop gambar via AI vision
- [x] Ask AI pill 720x78 -> chat 680x364, provider Gemini/OpenAI/
  Claude/Ollama, API key lokal, lampiran gambar/teks

## Tahap 4 — Settings + sistem
- [x] Settings window dedicated 816x728, sidebar 18 menu ikon
  warna, toggle/cycle/action jalan, pill tetap aktif
- [x] Backup harian lokal (Documents, keep 7, tanpa API key) +
  restore, autostart registry, tray menu penuh
- [x] Click-through idle, minimal cat-only; monitor pilihan,
  hide fullscreen, kustomisasi kucing belum
- GitHub Release native per versi; installer + migrasi data
  WebView2 belum

## Tahap 5 — pensiun WebView2
- Paritas dicek per halaman vs versi WebView2 di PC Aru
- Code signing dipertimbangkan di final (SmartScreen)

## v0.4.2 — fix video review Aru (2026-12-26)
- Header anti-tabrakan semua halaman/lebar: judul direservasi
  selebar teks asli, baterai + tanggal lengkap English + jam
  hanya di ruang tersisa sebelum eq/expand, font turun bertahap
  menurut ukuran DirectWrite (tanggal tidak disingkat)
- Pomodoro normal dirapatkan: Start/Reset/Skip utuh di atas
  dock (expand tetap); Water normal +250/+500 berdampingan +
  Reset lebar kelihatan; caption Timer normal tidak masuk dock
- Cuaca Widgets: parser JSON melewati `current_units`
  ("temperature_2m":"°C") ke nilai numerik `current` — akar
  "Could not load weather"; retry 3x di thread + retry otomatis
  saat halaman terbuka setelah gagal (jeda 15 dtk)
- Label hover dock utuh di dalam dock/panel + clamp horizontal
  (termasuk Settings di tepi kanan)
- Settings: pane kanan menyempit (kartu s.d. 763, toggle/cycle
  berakhir 743 dari 816), ukuran 816x728 ditegaskan saat dibuka
  + WM_DPICHANGED (scaling 125%); selalu restore + topmost +
  foreground + fokus saat dibuka, dan re-assert topmost pill
  tiap detik tidak lagi mengubur Settings di belakang panel
- Teks bantuan Clipboard wrap 2 baris, status OCR wrap rata
  tengah, placeholder Notes muat — tidak kepotong tepi kanan
- Compile-verified (cargo check target Windows + CI release);
  perilaku visual/native tetap perlu tes PC Aru

## v0.4.4 — audit semua halaman vs mockup (2026-12-26)
- All pages geometri preview persis (tile 100x76, grid y44,
  ikon/label terpusat), baris terakhir 5 tile terpusat simetris
  atas keluhan Aru (preview rata kiri), border tile aktif,
  close melingkar, hover naik 1px
- Pomodoro dua kolom mockup (kiri mode/jam34-64/sub/progress
  ungu, kanan This round/Start gradasi/Reset/bar sesi 1-4+Long/
  total); klik label mode = skip
- Water dua kolom mockup (angka/switch/sub/progress/Drink/
  Settings kiri, ring % kanan, expand ring 154); klik ring
  +500, klik angka reset
- Clipboard normal 306 + Add current/Paste test; OCR judul
  Screenshot OCR + Extract text; Translate normal vertikal;
  Notes + Note/Clear/Saved locally; Prayer jam+countdown
  bertumpuk; Timer progress penuh/catatan sebaris/expand 72;
  Calendar Import abu + label tahun; Shelf sub mockup;
  Music album 78 (lirik 74); header judul 18/20px x52 warna
  inline preview; dock slot 62 + label aktif tampil
- Sisa beda diketahui: Todo kolom kiri, Ask AI chrome chat,
  Settings brand/ikon menu, Shelf daftar dalam drop zone,
  lirik scroll/highlight, idle pill skala — tahap berikutnya
