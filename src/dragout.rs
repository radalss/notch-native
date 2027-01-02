//! Shelf drag-out native (v0.5.29, mockup ACC 2026-12-29):
//! file di Shelf bisa diseret keluar pill ke Explorer /
//! aplikasi lain via OLE Windows asli (DoDragDrop +
//! CF_HDROP, DROPEFFECT_COPY saja — copy, never move, item
//! tetap di Shelf; satu file sekali drag, sama WebView lama).
//!
//! IDataObject/IDropSource diimplementasikan sendiri:
//! - GetData CF_HDROP: DROPFILES + path wide double-null di
//!   HGLOBAL (fWide), jadi target drop menerima file asli.
//! - SetData menyimpan format lain (DragImageBits/
//!   DragContext dari IDragSourceHelper) dan GetData
//!   menduplikat HGLOBAL-nya, supaya ghost drag image shell
//!   jalan. Medium milik kita dilepas ReleaseStgMedium.
//! - QueryContinueDrag: Esc = cancel, tombol kiri lepas =
//!   drop. GiveFeedback = kursor default Windows (badge
//!   copy dari drop target, mis. "+ Copy to Documents").
//!
//! Ghost: chip bitmap nama file (DIB 32bpp alpha) via
//! IDragSourceHelper::InitializeFromBitmap; bila helper
//! gagal, drag tetap jalan tanpa ghost (kursor default).
//! DoDragDrop modal di thread UI (STA, OleInitialize sekali);
//! pemanggil WAJIB melepas borrow STATE dulu supaya timer/
//! hover polling tetap jalan selama drag.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use windows::core::{implement, w, Interface, Result, BOOL, HRESULT};
// Makro #[implement] mengembang ke path windows_core::...
use windows::core as windows_core;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MODIFIERKEYS_FLAGS, MK_LBUTTON};
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, IDragSourceHelper, SHCreateStdEnumFmtEtc, DROPFILES, SHDRAGIMAGE,
};

#[derive(Clone, Copy, PartialEq)]
pub enum ShelfDragResult {
    Copied,    // drop diterima target dengan DROPEFFECT_COPY
    Cancelled, // Esc / drop di tempat kosong / effect NONE
    Failed,    // file hilang / OLE error -> fallback copy path
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/* HGLOBAL berisi DROPFILES + satu path wide + double-null. */
fn make_hdrop(path: &str) -> Result<HGLOBAL> {
    let wide: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    let head = std::mem::size_of::<DROPFILES>();
    let total = head + wide.len() * 2;
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total)
            .map_err(|_| windows_core_err(E_OUTOFMEMORY))?;
        let ptr = GlobalLock(h);
        if ptr.is_null() {
            let _ = GlobalFree(Some(h));
            return Err(windows_core_err(E_OUTOFMEMORY));
        }
        let df = DROPFILES {
            pFiles: head as u32,
            pt: POINT::default(),
            fNC: BOOL(0),
            fWide: BOOL(1),
        };
        std::ptr::copy_nonoverlapping(&df as *const DROPFILES as *const u8, ptr as *mut u8, head);
        std::ptr::copy_nonoverlapping(
            wide.as_ptr(),
            (ptr as *mut u8).add(head) as *mut u16,
            wide.len(),
        );
        let _ = GlobalUnlock(h);
        Ok(h)
    }
}

fn windows_core_err(hr: HRESULT) -> windows::core::Error {
    windows::core::Error::from_hresult(hr)
}

/* Duplikat HGLOBAL (untuk GetData format tersimpan). */
fn dup_hglobal(src: HGLOBAL) -> Result<HGLOBAL> {
    unsafe {
        let size = GlobalSize(src);
        if size == 0 {
            return Err(windows_core_err(E_OUTOFMEMORY));
        }
        let dst = GlobalAlloc(GMEM_MOVEABLE, size)
            .map_err(|_| windows_core_err(E_OUTOFMEMORY))?;
        let s = GlobalLock(src);
        let d = GlobalLock(dst);
        if s.is_null() || d.is_null() {
            if !s.is_null() {
                let _ = GlobalUnlock(src);
            }
            if !d.is_null() {
                let _ = GlobalUnlock(dst);
            }
            let _ = GlobalFree(Some(dst));
            return Err(windows_core_err(E_OUTOFMEMORY));
        }
        std::ptr::copy_nonoverlapping(s as *const u8, d as *mut u8, size);
        let _ = GlobalUnlock(src);
        let _ = GlobalUnlock(dst);
        Ok(dst)
    }
}

struct StoredMedium {
    format: FORMATETC,
    medium: STGMEDIUM,
    owned: bool, // fRelease dari SetData
}

#[implement(IDataObject)]
struct ShelfDataObject {
    path: String,
    stored: RefCell<Vec<StoredMedium>>,
}

impl Drop for ShelfDataObject {
    fn drop(&mut self) {
        for mut s in self.stored.borrow_mut().drain(..) {
            if s.owned {
                unsafe { ReleaseStgMedium(&mut s.medium) };
            }
        }
    }
}

impl IDataObject_Impl for ShelfDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> Result<STGMEDIUM> {
        if pformatetcin.is_null() {
            return Err(windows_core_err(E_INVALIDARG));
        }
        let fmt = unsafe { *pformatetcin };
        if fmt.cfFormat == CF_HDROP.0 {
            if fmt.dwAspect & DVASPECT_CONTENT.0 == 0 {
                return Err(windows_core_err(DV_E_DVASPECT));
            }
            if fmt.tymed & (TYMED_HGLOBAL.0 as u32) == 0 {
                return Err(windows_core_err(DV_E_TYMED));
            }
            let h = make_hdrop(&self.path)?;
            return Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: h },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            });
        }
        // Format tersimpan (drag image shell): duplikat HGLOBAL.
        for s in self.stored.borrow().iter() {
            if s.format.cfFormat == fmt.cfFormat
                && s.format.dwAspect == fmt.dwAspect
                && s.format.lindex == fmt.lindex
            {
                if s.medium.tymed != TYMED_HGLOBAL.0 as u32
                    || fmt.tymed & (TYMED_HGLOBAL.0 as u32) == 0
                {
                    return Err(windows_core_err(DV_E_TYMED));
                }
                let h = dup_hglobal(unsafe { s.medium.u.hGlobal })?;
                return Ok(STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: h },
                    pUnkForRelease: std::mem::ManuallyDrop::new(None),
                });
            }
        }
        Err(windows_core_err(DV_E_FORMATETC))
    }

    fn GetDataHere(&self, _pformatetc: *const FORMATETC, _pmedium: *mut STGMEDIUM) -> Result<()> {
        Err(windows_core_err(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        if pformatetc.is_null() {
            return E_INVALIDARG;
        }
        let fmt = unsafe { *pformatetc };
        if fmt.cfFormat == CF_HDROP.0 {
            if fmt.dwAspect & DVASPECT_CONTENT.0 == 0 {
                return DV_E_DVASPECT;
            }
            if fmt.tymed & (TYMED_HGLOBAL.0 as u32) == 0 {
                return DV_E_TYMED;
            }
            return S_OK;
        }
        for s in self.stored.borrow().iter() {
            if s.format.cfFormat == fmt.cfFormat && s.format.dwAspect == fmt.dwAspect {
                return S_OK;
            }
        }
        DV_E_FORMATETC
    }

    fn GetCanonicalFormatEtc(
        &self,
        pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if pformatectin.is_null() || pformatetcout.is_null() {
            return E_INVALIDARG;
        }
        unsafe {
            *pformatetcout = *pformatectin;
            (*pformatetcout).ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }

    fn SetData(
        &self,
        pformatetc: *const FORMATETC,
        pmedium: *const STGMEDIUM,
        frelease: BOOL,
    ) -> Result<()> {
        if pformatetc.is_null() || pmedium.is_null() {
            return Err(windows_core_err(E_INVALIDARG));
        }
        let fmt = unsafe { *pformatetc };
        let medium = unsafe { std::ptr::read(pmedium) };
        let mut stored = self.stored.borrow_mut();
        // Ganti format yang sama: lepas medium lama bila milik kita.
        if let Some(pos) = stored.iter().position(|s| {
            s.format.cfFormat == fmt.cfFormat
                && s.format.dwAspect == fmt.dwAspect
                && s.format.lindex == fmt.lindex
        }) {
            let mut old = stored.remove(pos);
            if old.owned {
                unsafe { ReleaseStgMedium(&mut old.medium) };
            }
        }
        stored.push(StoredMedium {
            format: fmt,
            medium,
            owned: frelease.as_bool(),
        });
        Ok(())
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> Result<IEnumFORMATETC> {
        if dwdirection != DATADIR_GET.0 as u32 {
            return Err(windows_core_err(E_NOTIMPL));
        }
        let mut formats = vec![hdrop_format()];
        for s in self.stored.borrow().iter() {
            formats.push(s.format);
        }
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: windows::core::Ref<'_, IAdviseSink>,
    ) -> Result<u32> {
        Err(windows_core_err(OLE_E_ADVISENOTSUPPORTED))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> Result<()> {
        Err(windows_core_err(OLE_E_ADVISENOTSUPPORTED))
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(windows_core_err(OLE_E_ADVISENOTSUPPORTED))
    }
}

#[implement(IDropSource)]
struct ShelfDropSource;

impl IDropSource_Impl for ShelfDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if grfkeystate.0 & MK_LBUTTON.0 == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/* Chip ghost: DIB 32bpp alpha, bg gelap + nama file.
   Alpha dipaksa 255 setelah TextOut (GDI mengosongkan
   alpha di piksel teks). None = drag jalan tanpa ghost. */
fn make_drag_bitmap(name: &str) -> Option<HBITMAP> {
    let shown: String = if name.chars().count() > 30 {
        name.chars().take(29).collect::<String>() + "…"
    } else {
        name.to_string()
    };
    let w = (shown.chars().count() as i32 * 8 + 36).clamp(150, 300);
    let h = 38i32;
    unsafe {
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(bmp.into());
            return None;
        }
        let px = bits as *mut u32;
        for y in 0..h {
            for x in 0..w {
                let border = x == 0 || y == 0 || x == w - 1 || y == h - 1;
                // BGRA premultiplied, alpha 255: chip #232326,
                // tepi #48484a (mirip baris Shelf).
                *px.add((y * w + x) as usize) = if border { 0xFF48_484A } else { 0xFF23_2326 };
            }
        }
        // Badge ekstensi kuning Shelf di kiri.
        for y in 9..29 {
            for x in 10..42 {
                *px.add((y * w + x) as usize) = 0xFF4D_3A08;
            }
        }
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            let _ = DeleteObject(bmp.into());
            return None;
        }
        let old_bmp = SelectObject(dc, bmp.into());
        let font = CreateFontW(
            -15,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(dc, font.into());
        let _ = SetBkMode(dc, TRANSPARENT);
        let _ = SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let wide: Vec<u16> = shown.encode_utf16().collect();
        let _ = TextOutW(dc, 52, 10, &wide);
        let _ = SelectObject(dc, old_font);
        let _ = DeleteObject(font.into());
        let _ = SelectObject(dc, old_bmp);
        let _ = DeleteDC(dc);
        for i in 0..(w * h) as usize {
            let p = px.add(i);
            if *p >> 24 == 0 {
                *p |= 0xFF00_0000;
            }
        }
        Some(bmp)
    }
}

static OLE_INIT: Once = Once::new();
static OLE_OK: AtomicBool = AtomicBool::new(false);
/* Penanda drag-out internal: drop target Notch sendiri
   menolaknya, jadi file Shelf yang dijatuhkan balik ke
   Shelf tidak terduplikasi / tidak membuka ulang Shelf. */
static INTERNAL_DRAG: AtomicBool = AtomicBool::new(false);

pub fn internal_drag_active() -> bool {
    INTERNAL_DRAG.load(Ordering::SeqCst)
}

/* OleInitialize sekali untuk thread UI (drag-out + drop
   target drag-in berbagi). S_FALSE (sudah init) = sukses.
   Tidak di-uninitialize: seumur proses. */
pub fn ensure_ole() -> bool {
    OLE_INIT.call_once(|| unsafe {
        OLE_OK.store(OleInitialize(None).is_ok(), Ordering::SeqCst);
    });
    OLE_OK.load(Ordering::SeqCst)
}

/* Jalankan drag OLE satu file. Panggil dari thread UI
   TANPA memegang borrow STATE (DoDragDrop modal memompa
   pesan; timer/hover harus tetap bisa jalan). */
pub fn shelf_drag_out(path: &str) -> ShelfDragResult {
    if !std::path::Path::new(path).exists() {
        return ShelfDragResult::Failed;
    }
    if !ensure_ole() {
        return ShelfDragResult::Failed;
    }
    let data: IDataObject = ShelfDataObject {
        path: path.to_string(),
        stored: RefCell::new(Vec::new()),
    }
    .into();
    let source: IDropSource = ShelfDropSource.into();
    // Ghost chip via shell drag helper (best-effort).
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    if let Some(bmp) = make_drag_bitmap(&name) {
        let helper: std::result::Result<IDragSourceHelper, _> = unsafe {
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)
        };
        let mut handed_off = false;
        if let Ok(helper) = helper {
            let img = SHDRAGIMAGE {
                sizeDragImage: SIZE {
                    cx: 0,
                    cy: 0,
                },
                ptOffset: POINT { x: 20, y: 19 },
                hbmpDragImage: bmp,
                crColorKey: COLORREF(0xFFFF_FFFF), // CLR_NONE: pakai alpha
            };
            // Ukuran dari bitmap sendiri.
            let mut img = img;
            unsafe {
                let mut bm = BITMAP::default();
                if GetObjectW(
                    bmp.into(),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut BITMAP as *mut std::ffi::c_void),
                ) != 0
                {
                    img.sizeDragImage = SIZE {
                        cx: bm.bmWidth,
                        cy: bm.bmHeight.abs(),
                    };
                }
                if helper.InitializeFromBitmap(&img, &data).is_ok() {
                    handed_off = true; // helper pemilik bitmap sekarang
                }
            }
        }
        if !handed_off {
            unsafe {
                let _ = DeleteObject(bmp.into());
            }
        }
    }
    let mut effect = DROPEFFECT_NONE;
    INTERNAL_DRAG.store(true, Ordering::SeqCst);
    let hr = unsafe {
        DoDragDrop(
            &data,
            &source,
            DROPEFFECT_COPY, // copy saja, tidak pernah move/link
            &mut effect,
        )
    };
    INTERNAL_DRAG.store(false, Ordering::SeqCst);
    if hr == DRAGDROP_S_DROP {
        if effect.0 & DROPEFFECT_COPY.0 != 0 {
            ShelfDragResult::Copied
        } else {
            ShelfDragResult::Cancelled
        }
    } else if hr == DRAGDROP_S_CANCEL {
        ShelfDragResult::Cancelled
    } else {
        ShelfDragResult::Failed
    }
}
