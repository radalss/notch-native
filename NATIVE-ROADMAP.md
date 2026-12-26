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
- [x] 2c History per app (persisten maks 200) + detail grup +
  clear per app/all + Undo 8 detik (hover pause), ikon app asli
  (GetLogo, cache per app, fallback inisial)
- HUD volume/brightness/Caps, toast baterai/device

## Tahap 3 — halaman sisanya
- Widgets (cuaca Open-Meteo, minggu ini), Prayer (Aladhan, arc)
- Shelf drag-drop file + drag-out, Clipboard history
- Ask AI (provider + API key lokal, lampiran), OCR, Translate,
  Notes, Timer, Calendar ICS, Today
- All-pages grid, swipe dua jari, expand 680×364 per halaman

## Tahap 4 — Settings + sistem
- Settings window dedicated 816×728, sidebar ikon warna, semua menu
- Backup harian lokal + restore, autostart, tray menu penuh
- Click-through / layer mode, monitor pilihan, hide fullscreen
- Minimal/cat-only/almost-hidden, kustomisasi kucing
- Installer + GitHub Release native, migrasi data dari WebView2

## Tahap 5 — pensiun WebView2
- Paritas dicek per halaman vs versi WebView2 di PC Aru
- Code signing dipertimbangkan di final (SmartScreen)
