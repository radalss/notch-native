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
- Sisa beda mockup diimplementasikan di source 2026-12-26
  (lihat bagian terakhir; belum build)

## Sisa beda mockup — implementasi source (2026-12-26, belum build)
- TodoList 3 kolom preview: kiri x34 w232 count 44 done/total per
  tanggal terpilih, tombol kalender lingkaran 34 titik biru, sub
  Task Done Today/Tasks tgl, pill Add/Edit Task, Week/Month;
  panel tengah 244 #1c1c1e r22 (done bg hijau alpha, check biru,
  X hover, wrap+scroll); kalender kanan 252 tanpa kartu, header
  bulan + – ‹ ›, 42 sel, today #30d158, selected outline hijau,
  titik kuning, klik tanggal filter; minimize -> rail 44
  Calendar, panel 452 font 16.5, persisten (set_todoCalMin).
  Model todo bertanggal: format baru todo2=done|hari|task
  (task di-escape), format lama todo=done|task migrasi hari ini.
  Add/Edit inline di panel ("Type a task, press Enter…"),
  Enter simpan (Add unshift), Esc batal; input permanen bawah +
  tombol emas dihapus. Full 680 kolom dikompres.
- Shelf: kotak dashed r18 selalu ada (39,68,416,112 normal),
  kosong ⬇ Drop files here + sub preview, daftar DI DALAM kotak
  scroll baris h30 ikon ekstensi+nama ellipsis+copy+X, trash
  30x30 pojok kanan atas dalam kotak + konfirmasi Clear/Cancel,
  header N items/Clear all pill dihapus, drop unshift dedupe
  cap 30, copy path toast. Animasi: sukses drop pulse hijau
  0.8 dtk, baris baru drop-in stagger 70ms, hapus baris vacuum
  lurus ke trash, clear-all vacuum berurutan (60ms/baris) lalu
  kotak kosong. Drag-over (border #ffc233, scale 1.035, bg
  kuning .08 + glow, ikon bob) sudah digambar dari state
  shelf_drag_over, TAPI hover belum terpicu: WM_DROPFILES tidak
  memberi hover dan OLE IDropTarget belum diimplementasikan
  (risiko COM tanpa verifikasi build) — jujur belum.
- Settings: 18 menu urutan+glyph+warna preview (…Shelf, HUD &
  popups, Backup, Help, Tools, About; Clipboard & OCR bukan
  menu, toggle-nya di Tools), brand sidebar tile kucing +
  Notch Island/Settings, titlebar 32 "Notch Island Settings" +
  min/close 40x26, sidebar 239 #101012 + divider, hover,
  aktif #2c2c2e, 816x728 stride 34 tanpa scroll.
- Ask AI chat chrome preview: header generik+dock mati saat
  chat (dan pill), header back+kucing+Ask AI anything+
  Expand/Translate/Search, bar provider/model/Key/Clear r9,
  baris key tersembunyi + catatan, user bubble #2c2c2e r16,
  AI polos 15, error merah, busy "…", send redup saat busy,
  empty kosong, form attach+input pill+translate/search/
  expand+send, footer provider label + Copy/New chat pill.
  Copy jawaban terakhir + feedback Copied; Clear = kosongkan
  tetap chat, New chat = bersih + balik pill; translate/search
  jalur existing (hasil translate masuk chat). Attachment
  staging tray 1 file (chip ekstensi+nama+ukuran+X), terkirim
  saat Send; multi-file belum.
- Lirik panel: semua baris scroll wheel+drag, wrap, aktif
  highlight rgba(0,0,0,.55) r10 teks putih bold, nonaktif
  rgba(233,228,216,.42), hover, auto-scroll center, manual
  hold 4 detik, klik baris seek + reset hold, plain scroll
  tanpa seek/highlight, status tengah 16px, divider 336
  list x352.
- Idle pill skala preview: tinggi 55, radius bawah 30,
  padding 26 gap 8, maskot 42x34, ring 22, persen 12.5
  #7ee2a8, jam 24, eq bar4 gap3 total25 h20, lebar
  fit-content min 210 hormati toggle maskot/eq/baterai
  (ringMode off); idle lirik thumb 30 r8 teks 16 pad total
  123 maks 643 min 210. Notch size (115/130/150) diterapkan
  sebagai faktor skala seluruh pill idle; panel terbuka tetap
  ukuran terkunci (680x364, Notifications 840x520).
- Belum persis: drag-hover Shelf (OLE), tray lampiran
  multi-file, Week/Month di kolom kiri (preview di header),
  lirik aktif bold (bukan extrabold 800), error AI dideteksi
  dari awalan teks. Source-only, belum build/tes PC.

## v0.5.1 (2026-12-27, compile-verified, belum tes PC)
- Label jam arc Prayer: semua ukuran viewBox diskala sc
  (font efektif 9,6px, teks 25,2px terukur preview 09:13)
  + halo stroke preview + jaga jarak antar-label; expand
  sc=inner_w/280. Dulu font 11,5 tidak diskala -> menumpuk.
- Transisi ganti halaman: crossfade halaman lama keluar
  -dir*16 + baru masuk +dir*22, .36 dtk, arah posisi dock,
  judul header + warna ikon/label dock + pin ikut; clip panel.
- HUD charge/device tidak muncul di PC Aru (toggle nyala):
  enumerasi Bluetooth thread terpisah timeout 2,5 dtk (audio/
  USB tidak tertahan), baseline reset saat toggle dinyalakan,
  ACLineStatus 255 ditangani, tombol Test charge/device
  animation di Settings > HUD & popups, versi terlihat
  About/tray (toggle ada sejak v0.4.7, toast baru v0.5.0;
  exe lama yang masih jalan gejalanya persis ini).

## v0.5.2 (2026-12-27, compile-verified, belum tes PC)
- Equalizer idle/header/lirik: dulu simulasi sinus murni
  (main.rs eq, h=4+16*(0.5+0.5*sin(t*6+i*1.7))). Sekarang
  peak audio asli WASAPI IAudioMeterInformation.GetPeakValue
  endpoint render default, port persis WebView (audio_peak +
  smoothing main.js: poll 125ms, level min(1,peak*1.6),
  factors .55/1/.72/.88, decay .72). Peak gagal -> fallback
  gerak WebView + retry 5 dtk. Header eq kini hormati toggle
  equalizer juga (dulu selalu tampil saat play).

## v0.5.3 (2026-12-27, compile-verified, belum tes PC)
- Minimal notch toggle kini fungsi (dulu tidak dibaca):
  pill idle h40 pad18 jam18 maskot .82 persis WebView;
  Display mode Minimalistic cat 64x55 / almost hidden
  132x38. Font Settings persis preview: label 15,
  deskripsi 12.5, nilai cycle 13, menu 14, judul 24.
- Audit 84 key Settings: 44 cuma tersimpan -> diterapkan
  semua: datetime, batteryPct, sounds, fullscreen hide,
  idleCat, layerMode, ring water/todo, today/notifications
  page hide (dock/All/swipe), pageIcons, notchStyle
  floating, glass, softBg, accent, cat fur/eyes/accessory/
  size, openMode click, motionBlur (alpha+slide, bukan
  blur asli), animSpeed/reducedMotion spring, showLyrics,
  lyricOffset, lyricPill, albumArtPill, windowsToast,
  bellBadge, notifPreview pill+history, aiKeepHistory,
  todo reminder 08/18+snooze, weekStart, todoDefaultView,
  todoShowDone, todoConfirmDelete, pomo durasi fase,
  prayerBefore10 (dulu mismatch prayerEarly), prayerSound,
  prayerPauseMedia, prayerCity invalidate, prayerLocation
  GPS Geolocator fallback kota, shelfClick/startEmpty/
  remember, hudBrightness dxva2, hudLanguage, hudWifi
  Wlan, hudBluetooth gate, restore todos+settings.

## v0.5.5 (2026-12-27, compile-verified, belum tes PC)
- HUD tidak lagi overlapping panel terbuka: overlay HUD di
  draw_overlays (menimpa seek/controls Music, screenshot Aru
  Caps Lock on) dihapus. Persis preview showHud/showHudText
  (expanded -> tidak tampil di panel); HUD terbaru antre di
  hud_pending saat panel terbuka/toast aktif, flush ke pill
  idle 1800ms setelah panel nutup (antre >6 dtk dibuang).
  Volume/brightness/Caps/language/Wi-Fi + Test HUD semua
  lewat queue_hud. Teks kanan pill: persen untuk volume/
  brightness, teks penuh Caps/language/Wi-Fi; ikon preview.

## v0.5.6 (2026-12-27, compile-verified, belum tes PC)
- Brightness HUD belum bisa di v0.5.5: kode IOCTL salah
  (0x00230494 QUERY_SUPPORTED_BRIGHTNESS, nilai konstan,
  HUD tidak pernah terpicu) -> port persis WebView
  brightness_ddc().or_else(brightness_panel),
  IOCTL_VIDEO_GET_DISPLAY_BRIGHTNESS 0x0023049C,
  GENERIC_READ|WRITE, policy 1=DC selain itu AC, fallback
  LCD di semua cabang dxva2 gagal, poll throttle 250 ms.
- HUD Caps Lock ikon Aa gede-kecil + teks on/off tanpa
  slider (pilihan Aru 2026-12-27; preview showHudText
  slider 100%, beda dari preview dicatat).

## v0.5.7 (2026-12-27, compile-verified, belum tes PC)
- Headset colok/cabut: HUD volume down muncul dulu baru
  device connected (poll 4 dtk x2 anti-flap = telat s.d.
  8 dtk, volume endpoint berubah seketika). Poll
  audio/USB 1 dtk (BT tetap 4 dtk), HUD volume ditahan
  4 dtk sejak diff device pertama + HUD volume tampil/
  antre dibuang: toast device menang, tidak dobel.
- Gradasi Music panel: mockup dulu, belum dibuild,
  menunggu ACC Aru.

## v0.5.8 (2026-12-27, compile-verified, belum tes PC)
- Gradasi warna album (ACC mockup Aru 2026-12-27) persis
  WebView applyAlbumGradient: sample warna grid 24x24
  piksel jenuh, radial 112% 190% at 50% 134%, warna
  x0,62, alpha .19/.085/.025/0, crossfade .85 dtk antar
  lagu, expanded tidak masuk key. Teks lirik adaptif:
  luminansi efektif > .30 -> gelap #161616.
- Brightness v0.5.7 masih belum bisa di PC Aru (HUD
  Windows muncul, pill tidak): DDC panel internal bisa
  sukses tapi konstan, or_else tidak sampai LCD. Poll
  sekarang baca DDC+LCD, HUD bila salah satu berubah,
  nilai tampil LCD didahulukan. Tombol Test brightness
  di Settings > HUD & popups menampilkan nilai terbaca
  DDC/LCD + toggle untuk bukti macet di mana.

## v0.5.9 (2026-12-27, compile-verified, belum tes PC)
- Brightness v0.5.8 masih sama belum bisa di PC Aru:
  DDC+LCD dua-duanya tidak berubah/tidak terbaca di
  laptopnya (toggle/poll/queue_hud sehat, volume+Caps
  jalan). Sumber ketiga WMI WmiMonitorBrightness
  (root\WMI CurrentBrightness, sumber slider Windows),
  koneksi IWbemServices dipakai ulang. Poll tiga sumber
  pindah ke thread latar (DDC bisa blokir UI), hasil
  atomic, HUD bila sumber mana pun berubah, nilai
  tampil prioritas WMI > LCD > DDC. Test brightness
  menampilkan WMI/LCD/DDC + toggle.
