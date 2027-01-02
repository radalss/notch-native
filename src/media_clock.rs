//! Normalisasi timeline GSMTC + rekonsiliasi jam playback.
//!
//! Sebagian player/plugin (terutama plugin AIMP lama) melaporkan
//! timeline yang tidak masuk akal: `EndTime` kosong, durasi sangat
//! kecil, atau `EndTime` selalu sama dengan posisi sekarang. Kalau
//! posisi dijepit ke durasi seperti itu, posisi yang diekstrapolasi
//! UI maju lalu dipaksa mundur pada poll berikutnya (sawtooth),
//! sehingga baris lirik aktif bolak-balik.
//!
//! Modul ini murni (tanpa Win32) supaya urutan poll yang rusak bisa
//! disimulasikan di unit test.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    pub position: f64,
    /// 0 = durasi tidak diketahui.
    pub duration: f64,
}

fn sane(v: f64) -> Option<f64> {
    if v.is_finite() { Some(v) } else { None }
}

/// Normalisasi satu snapshot timeline GSMTC.
///
/// `age` = umur snapshot (`now - LastUpdatedTime`, detik) bila
/// diketahui. Age negatif (jam sumber di masa depan) dan age sangat
/// tua (>30 dtk, snapshot basi) diabaikan.
pub fn normalize_timeline(
    raw_position: f64,
    start: f64,
    end: f64,
    playing: bool,
    age: Option<f64>,
) -> Timeline {
    let raw = sane(raw_position).unwrap_or(0.0).max(0.0);
    let start = sane(start).unwrap_or(0.0).max(0.0);
    let end = sane(end).unwrap_or(0.0).max(0.0);

    // GSMTC normalnya StartTime=0 dan Position absolut. Sebagian
    // sumber melaporkan Position relatif; hanya kurangi start bila
    // memang masuk akal (raw >= start).
    let mut position = if start > 0.0 && raw >= start {
        raw - start
    } else {
        raw
    };

    let candidate = if end > start { end - start } else { 0.0 };
    let remaining = candidate - position;
    let duration_valid = candidate > 1.0
        // Posisi jauh melewati akhir: EndTime bukan durasi asli
        // (mis. end kecil tetap sementara lagu sudah menit-an).
        && position <= candidate + 2.0
        // Durasi sangat pendek yang sudah habis persis di posisi
        // sekarang hampir pasti EndTime=Position dari plugin, bukan
        // lagu 2 detik. Lagu pendek sah tetap aman: durasinya
        // dianggap tidak diketahui, posisi tidak dijepit.
        && !(candidate < 10.0 && remaining <= 0.75);
    let duration = if duration_valid { candidate } else { 0.0 };

    if playing {
        if let Some(age) = age.and_then(sane) {
            if (0.0..=30.0).contains(&age) {
                position += age;
            }
        }
    }
    if duration > 0.0 {
        position = position.clamp(0.0, duration);
    } else {
        position = position.max(0.0);
    }
    Timeline { position, duration }
}

/// True bila durasi ikut bergerak persis mengikuti posisi dan sisa
/// waktu selalu ~0: tanda `EndTime = Position` dari plugin. Di akhir
/// lagu sungguhan durasi tetap sementara posisi bergerak, jadi ini
/// false.
pub fn duration_tracks_position(
    prev_position: f64,
    prev_duration: f64,
    position: f64,
    duration: f64,
) -> bool {
    if prev_duration <= 0.0 || duration <= 0.0 {
        return false;
    }
    if duration - position > 0.75 || prev_duration - prev_position > 0.75 {
        return false;
    }
    let d_pos = position - prev_position;
    let d_dur = duration - prev_duration;
    d_pos > 0.4 && (d_dur - d_pos).abs() <= 0.35
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingSeek {
    pub target: f64,
    pub at_ms: u64,
    pub playing: bool,
    pub confirmations: u8,
}

/// Rekonsiliasi posisi poll baru terhadap jam lokal yang sudah
/// diekstrapolasi (`prev_position` = posisi tampil saat ini).
///
/// Aturan inti: selama lagu sama dan tetap playing, posisi tampil
/// tidak pernah mundur karena noise/stale snapshot. Lompatan besar
/// (seek sungguhan) harus terkonfirmasi poll berikutnya yang ikut
/// bergerak; reset-ke-0 / posisi beku dari plugin tidak pernah
/// terkonfirmasi karena tidak bergerak.
pub fn reconcile_position(
    prev_position: f64,
    same_track: bool,
    prev_playing: bool,
    incoming_position: f64,
    incoming_playing: bool,
    now_ms: u64,
    pending: Option<PendingSeek>,
) -> (f64, Option<PendingSeek>) {
    let prev = sane(prev_position).unwrap_or(0.0).max(0.0);
    let Some(incoming) = sane(incoming_position).map(|v| v.max(0.0)) else {
        return (prev, pending);
    };
    if !same_track {
        return (incoming, None);
    }

    // Konfirmasi lompatan besar dari poll sebelumnya: posisi baru
    // harus berada di sekitar target + waktu yang berlalu dan benar-
    // benar bergerak dari target (reset 0 / beku tidak bergerak).
    let confirmed = |p: PendingSeek| -> bool {
        if p.playing != incoming_playing {
            return false;
        }
        let elapsed = now_ms.saturating_sub(p.at_ms) as f64 / 1000.0;
        if !(0.2..=5.0).contains(&elapsed) {
            return false;
        }
        if incoming_playing {
            let expected = p.target + elapsed;
            let advanced = incoming - p.target;
            (incoming - expected).abs() <= 1.25
                && advanced >= 0.4
                && advanced <= elapsed + 1.25
        } else {
            (incoming - p.target).abs() <= 0.35
        }
    };

    if prev_playing && incoming_playing {
        let delta = incoming - prev;
        if (-0.35..=2.0).contains(&delta) {
            // Koreksi kecil: terima apa adanya (Spotify/browser).
            return (incoming, None);
        }
        if delta > 2.0 && delta <= 5.0 {
            // Maju agak jauh: dekati bertahap, jangan lompat.
            return (prev + (delta * 0.5).min(1.0), None);
        }
        if delta < -0.35 && delta >= -5.0 {
            // Mundur kecil = stale snapshot. Jam lokal menang;
            // jangan pernah mundur.
            return (prev, None);
        }
        // Lompatan besar dua arah: tunggu konfirmasi. Mundur jauh
        // ke dekat 0 butuh dua konfirmasi berurutan: pola reset
        // plugin 0,1,0,1 tidak pernah lolos, seek sungguhan ke
        // awal (0,1,2) diterima setelah dua poll.
        if let Some(p) = pending {
            if confirmed(p) {
                let need = if delta < -20.0 && incoming < 5.0 { 2 } else { 1 };
                if p.confirmations + 1 >= need {
                    return (incoming, None);
                }
                return (prev, Some(PendingSeek {
                    target: incoming,
                    at_ms: now_ms,
                    playing: true,
                    confirmations: p.confirmations + 1,
                }));
            }
        }
        return (prev, Some(PendingSeek {
            target: incoming,
            at_ms: now_ms,
            playing: true,
            confirmations: 0,
        }));
    }

    if prev_playing && !incoming_playing {
        // Pause: posisi pause yang wajar diterima. Reset drastis
        // ke 0 saat pause ditahan sampai terkonfirmasi.
        if incoming < prev - 5.0 {
            if let Some(p) = pending {
                if confirmed(p) {
                    return (incoming, None);
                }
            }
            return (prev, Some(PendingSeek {
                target: incoming,
                at_ms: now_ms,
                playing: false,
                confirmations: 0,
            }));
        }
        return (incoming, None);
    }

    if !prev_playing && incoming_playing {
        // Resume (mungkin setelah seek saat pause): terima.
        return (incoming, None);
    }

    // Sama-sama pause: seek maju diterima; reset drastis mundur
    // ditahan (akan diterima saat resume bila memang sungguhan).
    if incoming < prev - 5.0 {
        return (prev, Some(PendingSeek {
            target: incoming,
            at_ms: now_ms,
            playing: false,
            confirmations: 0,
        }));
    }
    (incoming, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn normalize_valid_timeline() {
        let t = normalize_timeline(65.0, 0.0, 213.0, true, Some(0.5));
        approx(t.position, 65.5);
        approx(t.duration, 213.0);
        // Dekat akhir lagu sungguhan tetap valid.
        let t = normalize_timeline(212.5, 0.0, 213.0, true, Some(2.0));
        approx(t.position, 213.0);
        approx(t.duration, 213.0);
    }

    #[test]
    fn normalize_aimp_end_zero_preserves_position() {
        // EndTime=0: dulu posisi dijepit ke 0 tiap poll.
        let t = normalize_timeline(65.0, 0.0, 0.0, true, Some(0.5));
        approx(t.position, 65.5);
        approx(t.duration, 0.0);
        // Start=end=posisi juga tidak menjepit.
        let t = normalize_timeline(2.0, 0.0, 2.0, true, None);
        approx(t.position, 2.0);
        approx(t.duration, 0.0);
    }

    #[test]
    fn normalize_tiny_or_stale_end_is_unknown() {
        // Durasi kecil tetap sementara posisi sudah jauh.
        let t = normalize_timeline(120.0, 0.0, 1.0, true, None);
        approx(t.position, 120.0);
        approx(t.duration, 0.0);
        // NaN/infinity tidak meledak.
        let t = normalize_timeline(f64::NAN, f64::INFINITY, f64::NAN, true, Some(f64::NAN));
        approx(t.position, 0.0);
        approx(t.duration, 0.0);
    }

    #[test]
    fn normalize_age_rules() {
        // Age masa depan / basi diabaikan; pause tidak ditambah age.
        approx(normalize_timeline(10.0, 0.0, 100.0, true, Some(-5.0)).position, 10.0);
        approx(normalize_timeline(10.0, 0.0, 100.0, true, Some(60.0)).position, 10.0);
        approx(normalize_timeline(10.0, 0.0, 100.0, false, Some(5.0)).position, 10.0);
        // Tanpa durasi, age tetap ditambah tanpa jepit ke 0.
        approx(normalize_timeline(10.0, 0.0, 0.0, true, Some(3.0)).position, 13.0);
    }

    #[test]
    fn duration_tracks_position_detection() {
        // EndTime=Position: durasi ikut naik persis posisi.
        assert!(duration_tracks_position(120.0, 120.0, 121.0, 121.0));
        // Akhir lagu sungguhan: durasi tetap.
        assert!(!duration_tracks_position(212.0, 213.0, 213.0, 213.0));
        // Tengah lagu normal: sisa waktu besar.
        assert!(!duration_tracks_position(60.0, 213.0, 61.0, 213.0));
    }

    /// Simulasi poll 1 detik: jam lokal diekstrapolasi +1 tiap poll,
    /// lalu direkonsiliasi dengan posisi masuk.
    fn simulate(incoming: &[f64]) -> Vec<f64> {
        let mut shown = incoming[0];
        let mut pending = None;
        let mut out = vec![shown];
        for (i, &inc) in incoming.iter().enumerate().skip(1) {
            let prev = shown + 1.0; // ekstrapolasi 1 detik
            let (pos, p) = reconcile_position(
                prev, true, true, inc, true, (i as u64) * 1000, pending);
            shown = pos;
            pending = p;
            out.push(shown);
        }
        out
    }

    #[test]
    fn reconcile_aimp_reset_zero_sawtooth() {
        // Plugin reset posisi ke 0/1 bergantian: tampil harus monoton.
        let out = simulate(&[40.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0]);
        for w in out.windows(2) {
            assert!(w[1] >= w[0], "mundur: {out:?}");
        }
        assert!(*out.last().unwrap() >= 45.0, "{out:?}");
    }

    #[test]
    fn reconcile_frozen_position() {
        let out = simulate(&[40.0, 40.0, 40.0, 40.0, 40.0, 40.0, 40.0, 40.0]);
        for w in out.windows(2) {
            assert!(w[1] > w[0], "beku/mundur: {out:?}");
        }
    }

    #[test]
    fn reconcile_stale_snapshot_small_back() {
        // Snapshot selalu telat 1 detik: tidak boleh mundur.
        let out = simulate(&[40.0, 40.0, 41.0, 42.0, 43.0]);
        for w in out.windows(2) {
            assert!(w[1] >= w[0], "mundur: {out:?}");
        }
    }

    #[test]
    fn reconcile_genuine_seek_back_confirmed() {
        // Seek mundur 30 dtk sungguhan: diterima setelah konfirmasi.
        let out = simulate(&[60.0, 30.0, 31.0, 32.0]);
        approx(out[1], 61.0); // ditahan satu poll
        approx(out[2], 31.0); // terkonfirmasi bergerak
        approx(out[3], 32.0);
    }

    #[test]
    fn reconcile_seek_to_start_needs_two_confirmations() {
        let out = simulate(&[60.0, 0.0, 1.0, 2.0, 3.0]);
        approx(out[1], 61.0);
        approx(out[2], 62.0);
        approx(out[3], 2.0);
        approx(out[4], 3.0);
    }

    #[test]
    fn reconcile_genuine_seek_forward_confirmed() {
        let out = simulate(&[10.0, 90.0, 91.0, 92.0]);
        approx(out[1], 11.0);
        approx(out[2], 91.0);
        approx(out[3], 92.0);
    }

    #[test]
    fn reconcile_pause_and_track_change() {
        // Pause wajar diterima.
        let (pos, _) = reconcile_position(60.0, true, true, 59.8, false, 1000, None);
        approx(pos, 59.8);
        // Pause reset ke 0 ditahan, lalu terkonfirmasi poll berikut.
        let (pos, p) = reconcile_position(60.0, true, true, 0.0, false, 1000, None);
        approx(pos, 60.0);
        let (pos, _) = reconcile_position(pos, true, false, 0.0, false, 2000, p);
        // Sama-sama pause: reset drastis tetap ditahan sampai resume.
        approx(pos, 60.0);
        let (pos, _) = reconcile_position(pos, true, false, 0.0, true, 3000, None);
        approx(pos, 0.0);
        // Ganti lagu: langsung terima.
        let (pos, p) = reconcile_position(60.0, false, true, 3.0, true, 1000, None);
        approx(pos, 3.0);
        assert!(p.is_none());
    }
}
