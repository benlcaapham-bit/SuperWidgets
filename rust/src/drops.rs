// Nhận thứ đang được kéo qua dock và qua ảnh xem trước. Việc phải làm do dock.rs quyết định.
use crate::files::files_of;
use windows::Win32::Foundation::*;
use windows::Win32::System::{Com::*, Ole::*, SystemServices::MODIFIERKEYS_FLAGS};
use windows::core::*;

#[implement(IDropTarget)]
struct Target {
    win: isize,
    files: std::cell::Cell<bool>,
}
impl Target_Impl {
    /// Chỉ nhận khi thả được thật; thứ khác vẫn đi ngang để gọi cửa sổ lên.
    fn over(&self, at: Option<&POINTL>, effect: *mut DROPEFFECT) {
        let can = crate::with_app(|a| a.haul(self.win, at.map(|p| POINT { x: p.x, y: p.y }), self.files.get())).unwrap_or(false);
        let may = unsafe { if effect.is_null() { DROPEFFECT_NONE } else { *effect } };
        let as_ = [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|e| can && may & *e != DROPEFFECT_NONE).unwrap_or(DROPEFFECT_NONE);
        if !effect.is_null() {
            unsafe { *effect = as_ };
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.files.set(!files_of(&d).is_empty());
        self.over(Some(at), effect);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.over(Some(at), effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.over(None, std::ptr::null_mut());
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.over(Some(at), effect);
        let l = if unsafe { *effect } == DROPEFFECT_NONE { vec![] } else { files_of(&d) };
        crate::with_app(|a| {
            a.unload(self.win, POINT { x: at.x, y: at.y }, l);
            a.haul(self.win, None, false);
        });
        Ok(())
    }
}
pub fn accept(h: HWND) {
    let t: IDropTarget = Target { win: h.0 as isize, files: Default::default() }.into();
    unsafe { _ = RegisterDragDrop(h, &t) };
}
