//! External file drag-in (v0.5.33): real OLE IDropTarget on
//! the main layered window, so dragging files from Explorer
//! over the idle pill opens Shelf (or Ask AI attachments when
//! Ask AI is already open) before the drop happens.
//!
//! The handler lives in main.rs (it owns STATE and geometry);
//! this module only speaks OLE: CF_HDROP extraction, copy-only
//! effect, and refusing Notch's own Shelf drag-out so a file
//! dropped back onto Shelf is never re-added.

use std::cell::RefCell;
use windows::core::{implement, Interface, Ref, Result};
// Makro #[implement] mengembang ke path windows_core::...
use windows::core as windows_core;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, IDropTargetHelper, DROPFILES};

#[derive(Clone)]
pub enum DropEvent {
    Enter { paths: Vec<String>, x: i32, y: i32 },
    Over { paths: Vec<String>, x: i32, y: i32 },
    Leave,
    Drop { paths: Vec<String>, x: i32, y: i32 },
}

/// Return true when the point is an accepted copy drop zone.
pub type DropHandler = fn(DropEvent) -> bool;

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn query_files(data: &IDataObject) -> bool {
    unsafe { data.QueryGetData(&hdrop_format()) == S_OK }
}

/// Extract CF_HDROP paths. Some sources only materialize the
/// data on Drop; then this returns empty on Enter and the
/// count is simply unknown until the drop.
fn extract_paths(data: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut medium) = data.GetData(&hdrop_format()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            let h = medium.u.hGlobal;
            let size = GlobalSize(h);
            let ptr = GlobalLock(h);
            if !ptr.is_null() && size >= std::mem::size_of::<DROPFILES>() {
                let bytes = std::slice::from_raw_parts(ptr as *const u8, size);
                let offset = u32::from_le_bytes(
                    bytes[0..4].try_into().unwrap_or([0; 4])) as usize;
                let wide = u32::from_le_bytes(
                    bytes[16..20].try_into().unwrap_or([0; 4])) != 0;
                if offset < size {
                    if wide {
                        let units: Vec<u16> = bytes[offset..]
                            .chunks_exact(2)
                            .map(|c| u16::from_le_bytes([c[0], c[1]]))
                            .collect();
                        let mut start = 0usize;
                        for i in 0..units.len() {
                            if units[i] == 0 {
                                if i == start { break; }
                                out.push(String::from_utf16_lossy(
                                    &units[start..i]));
                                start = i + 1;
                                if out.len() >= 200 { break; }
                            }
                        }
                    } else {
                        for part in bytes[offset..].split(|b| *b == 0) {
                            if part.is_empty() { break; }
                            out.push(String::from_utf8_lossy(part).into_owned());
                            if out.len() >= 200 { break; }
                        }
                    }
                }
                let _ = GlobalUnlock(h);
            }
        }
        ReleaseStgMedium(&mut medium);
        out
    }
}

#[implement(IDropTarget)]
struct NotchDropTarget {
    handler: DropHandler,
    hwnd: HWND,
    paths: RefCell<Vec<String>>,
    has_files: RefCell<bool>,
    helper: RefCell<Option<IDropTargetHelper>>,
    helper_active: RefCell<bool>,
}

impl NotchDropTarget {
    fn set_effect(&self, accepted: bool, pdweffect: *mut DROPEFFECT) {
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if accepted {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
    }

    fn allowed_copy(pdweffect: *mut DROPEFFECT) -> bool {
        !pdweffect.is_null()
            && unsafe { (*pdweffect).0 & DROPEFFECT_COPY.0 != 0 }
    }

    fn helper(&self) -> Option<IDropTargetHelper> {
        if let Some(h) = self.helper.borrow().clone() {
            return Some(h);
        }
        let created: std::result::Result<IDropTargetHelper, _> = unsafe {
            CoCreateInstance(&CLSID_DragDropHelper, None,
                             CLSCTX_INPROC_SERVER)
        };
        if let Ok(h) = created {
            *self.helper.borrow_mut() = Some(h.clone());
            Some(h)
        } else {
            None
        }
    }

    fn helper_enter(&self, data: Option<&IDataObject>, pt: &POINTL,
                    effect: DROPEFFECT) {
        let Some(data) = data else { return };
        if let Some(h) = self.helper() {
            let point = POINT { x: pt.x, y: pt.y };
            unsafe {
                if h.DragEnter(self.hwnd, data, &point, effect).is_ok() {
                    *self.helper_active.borrow_mut() = true;
                }
            }
        }
    }
    fn helper_over(&self, pt: &POINTL, effect: DROPEFFECT) {
        if *self.helper_active.borrow() {
            if let Some(h) = self.helper() {
                let point = POINT { x: pt.x, y: pt.y };
                unsafe { let _ = h.DragOver(&point, effect); }
            }
        }
    }
    fn helper_leave(&self) {
        if *self.helper_active.borrow() {
            if let Some(h) = self.helper() {
                unsafe { let _ = h.DragLeave(); }
            }
            *self.helper_active.borrow_mut() = false;
        }
    }
    fn helper_drop(&self, data: Option<&IDataObject>, pt: &POINTL,
                   effect: DROPEFFECT) {
        if *self.helper_active.borrow() {
            if let Some(h) = self.helper() {
                let point = POINT { x: pt.x, y: pt.y };
                unsafe {
                    let _ = h.Drop(data, &point, effect);
                }
            }
            *self.helper_active.borrow_mut() = false;
        }
    }
}

impl IDropTarget_Impl for NotchDropTarget_Impl {
    fn DragEnter(&self, pdataobj: Ref<'_, IDataObject>,
                 _grfkeystate: MODIFIERKEYS_FLAGS, pt: &POINTL,
                 pdweffect: *mut DROPEFFECT) -> Result<()> {
        // Notch's own Shelf drag-out: never a drop target for
        // itself (no duplicate re-add, no Shelf reopening).
        // Copy only: a source that does not allow COPY is
        // refused rather than silently turned into move/link.
        if crate::dragout::internal_drag_active()
            || !NotchDropTarget::allowed_copy(pdweffect) {
            *self.has_files.borrow_mut() = false;
            self.paths.borrow_mut().clear();
            self.helper_leave();
            self.set_effect(false, pdweffect);
            return Ok(());
        }
        let (has, paths) = match pdataobj.as_ref() {
            Some(data) if query_files(data) => (true, extract_paths(data)),
            _ => (false, Vec::new()),
        };
        *self.has_files.borrow_mut() = has;
        *self.paths.borrow_mut() = paths.clone();
        let accepted = has && (self.handler)(DropEvent::Enter {
            paths, x: pt.x, y: pt.y,
        });
        let effect = if accepted { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        // Shell drag ghost (best effort). The helper receives
        // the negotiated effect so its badge matches ours.
        self.helper_enter(pdataobj.as_ref(), pt, effect);
        self.set_effect(accepted, pdweffect);
        Ok(())
    }

    fn DragOver(&self, _grfkeystate: MODIFIERKEYS_FLAGS, pt: &POINTL,
                pdweffect: *mut DROPEFFECT) -> Result<()> {
        if !*self.has_files.borrow()
            || crate::dragout::internal_drag_active()
            || !NotchDropTarget::allowed_copy(pdweffect) {
            self.helper_over(pt, DROPEFFECT_NONE);
            self.set_effect(false, pdweffect);
            return Ok(());
        }
        let accepted = (self.handler)(DropEvent::Over {
            paths: self.paths.borrow().clone(), x: pt.x, y: pt.y,
        });
        let effect = if accepted { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        self.helper_over(pt, effect);
        self.set_effect(accepted, pdweffect);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        *self.has_files.borrow_mut() = false;
        self.paths.borrow_mut().clear();
        self.helper_leave();
        let _ = (self.handler)(DropEvent::Leave);
        Ok(())
    }

    fn Drop(&self, pdataobj: Ref<'_, IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS, pt: &POINTL,
            pdweffect: *mut DROPEFFECT) -> Result<()> {
        let paths = match pdataobj.as_ref() {
            Some(data) => {
                let fresh = extract_paths(data);
                if fresh.is_empty() {
                    self.paths.borrow().clone()
                } else {
                    fresh
                }
            }
            None => self.paths.borrow().clone(),
        };
        *self.has_files.borrow_mut() = false;
        self.paths.borrow_mut().clear();
        let accepted = !paths.is_empty()
            && NotchDropTarget::allowed_copy(pdweffect)
            && !crate::dragout::internal_drag_active()
            && (self.handler)(DropEvent::Drop {
                paths, x: pt.x, y: pt.y,
            });
        let effect = if accepted { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        self.helper_drop(pdataobj.as_ref(), pt, effect);
        self.set_effect(accepted, pdweffect);
        Ok(())
    }
}

/// Register the drop target. Caller keeps the returned COM
/// object alive for the window's lifetime and calls
/// `unregister` before destroying the window.
pub fn register(hwnd: HWND, handler: DropHandler)
    -> std::result::Result<IDropTarget, String> {
    if !crate::dragout::ensure_ole() {
        return Err("OleInitialize failed".into());
    }
    let target: IDropTarget = NotchDropTarget {
        handler,
        hwnd,
        paths: RefCell::new(Vec::new()),
        has_files: RefCell::new(false),
        helper: RefCell::new(None),
        helper_active: RefCell::new(false),
    }.into();
    unsafe {
        RegisterDragDrop(hwnd, &target)
            .map_err(|e| format!("RegisterDragDrop: {e}"))?;
    }
    Ok(target)
}

pub fn unregister(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}
