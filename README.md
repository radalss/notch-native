# Notch Native

Konversi bertahap Notch Island (Tauri/WebView2) ke full native
Rust (Win32 + Direct2D), tanpa browser engine. Rencana dan status
per tahap: [NATIVE-ROADMAP.md](NATIVE-ROADMAP.md).

Tahap 1 (shell harian):

- Hover pill: expand, keluar: collapse tanpa bounce, pin menahan terbuka
- Idle: kucing + jam + baterai, equalizer hanya saat musik play
- Music asli dari Windows media session: seek, prev/play/next,
  slider volume yang bisa di-drag
- Dock Music/Pomodoro/Water/TodoList beda warna, klik untuk pindah
- Pomodoro jalan, Water + Todo persisten di
  `%APPDATA%\NotchNative\state.txt`
- Single-instance, tray menu / klik kanan pill untuk keluar
- Panel menampilkan frame time + working set untuk perbandingan RAM

Versi WebView2 tetap fallback sampai native setara.

## Full 17 halaman (2026-12-26)

Sesuai preview WebView2: Music (album art + lirik toggle-only),
Pomodoro, Water, Shelf drag-drop, TodoList + kalender, Ask AI
(pill/chat, provider + API key lokal, lampiran), Widgets, Prayer,
Clipboard, OCR, Timer, Calendar ICS, Notes, Translate, Today,
Notifications history per app + Undo, Settings dedicated 816x728
(18 menu). Dock scroll + All-pages grid, expand 680x364
(Notifications 840x520). Data lokal `%APPDATA%\NotchNative\`,
backup harian ke Documents (tanpa API key). Extras/reminder
default off.
