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
