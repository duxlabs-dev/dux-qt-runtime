//! Drags out of windows and into them, which are objects of COM.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ptr::null_mut;

use windows::Win32::Foundation::{
    COLORREF, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, DV_E_TYMED, E_NOTIMPL,
    HGLOBAL, HWND, OLE_E_ADVISENOTSUPPORTED, POINT, POINTL, S_OK, SIZE,
};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject,
    IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, IStream, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_MOVE, DROPEFFECT_NONE, DoDragDrop, IDropSource, IDropSource_Impl, IDropTarget,
    IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, IDragSourceHelper, IDropTargetHelper, SHCreateStdEnumFmtEtc, SHDRAGIMAGE,
};
use windows::core::{BOOL, HRESULT, Ref, Result, implement};

use super::{copy, format_number, guard, keep};

/// `Qt.TargetMoveAction`: who took it has moved it already, and nothing is left to remove.
const MOVED: u32 = 0x8002;

/// OLE on this thread, until it is dropped there. Windows counts them.
struct Ole(PhantomData<*const ()>);

impl Ole {
    fn new() -> Result<Self> {
        // SAFETY: the type stays on this thread, so that each is matched by the call below.
        unsafe { OleInitialize(None) }.map(|()| Self(PhantomData))
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: made only after the call above, on the same thread.
        unsafe { OleUninitialize() };
    }
}

/// Premultiplied BGRA from the top, and the pixel in it where the pointer is.
pub struct Picture {
    pub size: (i32, i32),
    pub bgra: Vec<u8>,
    pub spot: (i32, i32),
}

/// Has the pointer carry these formats until the button is let go of, for which it runs a loop of its own. The numbers of
/// `actions` are the same in Qt and Windows. 0 is returned if nobody took it.
pub fn drag(items: Vec<(u32, Vec<u8>)>, picture: Option<Picture>, actions: u32) -> Result<u32> {
    let _ole = Ole::new()?;
    let done = format_number("Performed DropEffect");
    let data: IDataObject =
        Data { own: items.into_iter().map(|(f, b)| (f as u16, b)).collect(), given: RefCell::default() }.into();
    if let Some(p) = picture {
        // Without it the pointer alone shows the drag.
        _ = show(&data, &p);
    }
    let source: IDropSource = Source.into();
    let mut effect = DROPEFFECT_NONE;
    // SAFETY: both objects and the number outlive the call.
    let end = unsafe { DoDragDrop(&data, &source, DROPEFFECT(actions), &mut effect) };
    if end != DRAGDROP_S_DROP {
        return if end == DRAGDROP_S_CANCEL { Ok(0) } else { end.ok().map(|()| 0) };
    }
    // Explorer moves files itself, and then says that nothing is left to do.
    let done = read(&data, done as u16).and_then(|b| Some(u32::from_le_bytes(*b.first_chunk()?)));
    Ok(if effect == DROPEFFECT_NONE && done == Some(DROPEFFECT_MOVE.0) { MOVED } else { effect.0 & 7 })
}

fn show(data: &IDataObject, p: &Picture) -> Result<()> {
    let (width, height) = p.size;
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        // From the top.
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let info = BITMAPINFO { bmiHeader: head, ..Default::default() };
    if width <= 0 || height <= 0 || p.bgra.len() != width as usize * height as usize * 4 {
        return Err(DV_E_FORMATETC.into());
    }
    let mut at = null_mut::<c_void>();
    // SAFETY: the bitmap has as many bytes as were just counted. It is the helper's once that takes it, or else ours.
    unsafe {
        let helper: IDragSourceHelper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
        let bitmap: HBITMAP = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut at, None, 0)?;
        at.cast::<u8>().copy_from_nonoverlapping(p.bgra.as_ptr(), p.bgra.len());
        let image = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: width, cy: height },
            ptOffset: POINT { x: p.spot.0, y: p.spot.1 },
            hbmpDragImage: bitmap,
            // No color stands for clear.
            crColorKey: COLORREF(u32::MAX),
        };
        helper.InitializeFromBitmap(&image, data).inspect_err(|_| _ = DeleteObject(bitmap.into()))
    }
}

fn etc(format: u16, tymed: u32) -> FORMATETC {
    FORMATETC { cfFormat: format, ptd: null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed }
}

/// What a data object has of a format, if it has it in memory.
fn read(data: &IDataObject, format: u16) -> Option<Vec<u8>> {
    // SAFETY: the medium is ours after the call. It says which of its fields counts, and goes once it is copied.
    unsafe {
        let mut medium = data.GetData(&etc(format, TYMED_HGLOBAL.0 as u32)).ok()?;
        let bytes = if medium.tymed == TYMED_HGLOBAL.0 as u32 { copy(medium.u.hGlobal.0) } else { None };
        ReleaseStgMedium(&mut medium);
        bytes
    }
}

fn formats(data: &IDataObject) -> Vec<u32> {
    // SAFETY: each entry is ours, and points to nothing unless it is for a printer.
    unsafe {
        let Ok(list) = data.EnumFormatEtc(DATADIR_GET.0 as u32) else { return Vec::new() };
        let next = || {
            let (mut one, mut n) = ([FORMATETC::default()], 0);
            (list.Next(&mut one, Some(&mut n)) == S_OK && n == 1).then(|| one[0].cfFormat.into())
        };
        std::iter::from_fn(next).collect()
    }
}

/// What others put into the data of a drag.
enum Given {
    Bytes(Vec<u8>),
    Stream(IStream),
}

#[implement(IDataObject)]
struct Data {
    own: Vec<(u16, Vec<u8>)>,
    /// The picture beside the pointer, and what the taker says it did.
    given: RefCell<Vec<(u16, Given)>>,
}

impl Data {
    /// The kind of medium for it.
    fn kind(&self, format: u16) -> Option<u32> {
        let given = self.given.borrow();
        let kind = given.iter().find(|g| g.0 == format).map(|(_, g)| match g {
            Given::Bytes(_) => TYMED_HGLOBAL,
            Given::Stream(_) => TYMED_ISTREAM,
        });
        kind.or_else(|| self.own.iter().any(|o| o.0 == format).then_some(TYMED_HGLOBAL)).map(|t| t.0 as u32)
    }
}

impl IDataObject_Impl for Data_Impl {
    fn GetData(&self, wanted: *const FORMATETC) -> Result<STGMEDIUM> {
        // SAFETY: Windows passes one for the call.
        let wanted = unsafe { *wanted };
        let kind = self.kind(wanted.cfFormat).ok_or(DV_E_FORMATETC)?;
        if kind & wanted.tymed == 0 {
            return Err(DV_E_TYMED.into());
        }
        let given = self.given.borrow();
        let bytes = match given.iter().find(|g| g.0 == wanted.cfFormat) {
            Some((_, Given::Stream(s))) => {
                let u = STGMEDIUM_0 { pstm: ManuallyDrop::new(Some(s.clone())) };
                return Ok(STGMEDIUM { tymed: kind, u, pUnkForRelease: ManuallyDrop::new(None) });
            }
            Some((_, Given::Bytes(b))) => b,
            None => &self.own.iter().find(|o| o.0 == wanted.cfFormat).ok_or(DV_E_FORMATETC)?.1,
        };
        let u = STGMEDIUM_0 { hGlobal: HGLOBAL(keep(bytes).ok_or(DV_E_TYMED)?) };
        Ok(STGMEDIUM { tymed: kind, u, pUnkForRelease: ManuallyDrop::new(None) })
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, wanted: *const FORMATETC) -> HRESULT {
        // SAFETY: Windows passes one for the call.
        let wanted = unsafe { *wanted };
        match self.kind(wanted.cfFormat) {
            Some(kind) if kind & wanted.tymed != 0 => S_OK,
            Some(_) => DV_E_TYMED,
            None => DV_E_FORMATETC,
        }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        // SAFETY: Windows passes room for one.
        unsafe { (*out).ptd = null_mut() };
        E_NOTIMPL
    }

    fn SetData(&self, format: *const FORMATETC, medium: *const STGMEDIUM, ours: BOOL) -> Result<()> {
        // SAFETY: Windows passes both for the call. The medium says which of its fields counts, and what is kept of it
        // is a copy, or counted. If it is ours, it goes here.
        unsafe {
            let (format, medium) = ((*format).cfFormat, &*medium);
            let given = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
                copy(medium.u.hGlobal.0).map(Given::Bytes)
            } else if medium.tymed == TYMED_ISTREAM.0 as u32 {
                (*medium.u.pstm).clone().map(Given::Stream)
            } else {
                None
            };
            let mut all = self.given.borrow_mut();
            let given = given.ok_or(DV_E_TYMED)?;
            all.retain(|g| g.0 != format);
            all.push((format, given));
            if ours.as_bool() {
                ReleaseStgMedium(std::ptr::from_ref(medium).cast_mut());
            }
        }
        Ok(())
    }

    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let all: Vec<_> = self.own.iter().map(|o| etc(o.0, TYMED_HGLOBAL.0 as u32)).collect();
        // SAFETY: the list is copied.
        unsafe { SHCreateStdEnumFmtEtc(&all) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<'_, IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, held: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if held.0 & (MK_LBUTTON.0 | MK_MBUTTON.0 | MK_RBUTTON.0) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// What happens over a window, at this pixel of the desktop.
pub enum Over {
    Enter { at: (i32, i32), formats: Vec<u32>, actions: u32 },
    Move { at: (i32, i32), actions: u32, keys: u32 },
    Leave,
    Drop { at: (i32, i32), actions: u32, data: Vec<(u32, Vec<u8>)> },
}

/// Hears of what is dragged over a window, until it is dropped, which has to come before the window's end.
pub struct Target {
    window: HWND,
    _ole: Ole,
}

impl Target {
    /// `hear` gives the action with which the window takes it, or 0.
    /// Only what `knows` a format of is read.
    pub fn new(window: isize, knows: fn(u32) -> bool, hear: impl Fn(Over) -> u32 + 'static) -> Result<Self> {
        let (window, ole) = (HWND(super::hwnd(window)), Ole::new()?);
        // SAFETY: OLE is set up. Without the helper there are no pictures beside the pointer.
        let helper = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok();
        let target: IDropTarget =
            Hears { window, helper, knows, hear: Box::new(hear), offered: Cell::default() }.into();
        // SAFETY: as above, and a window that is gone is an error.
        unsafe { RegisterDragDrop(window, &target)? };
        Ok(Self { window, _ole: ole })
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        // SAFETY: a window that is gone is an error.
        _ = unsafe { RevokeDragDrop(self.window) };
    }
}

#[implement(IDropTarget)]
struct Hears {
    window: HWND,
    helper: Option<IDropTargetHelper>,
    knows: fn(u32) -> bool,
    hear: Box<dyn Fn(Over) -> u32>,
    /// The actions of what is over it.
    offered: Cell<u32>,
}

impl Hears {
    fn tell(&self, what: Over) -> u32 {
        let mut answer = 0;
        guard(|| answer = (self.hear)(what));
        answer
    }

    /// Tells it and writes the answer, unless it isn't one of those allowed.
    fn answer(&self, what: Over, effect: *mut DROPEFFECT) -> DROPEFFECT {
        let answer = DROPEFFECT(self.tell(what) & self.offered.get());
        // SAFETY: Windows passes room for one in all calls that lead here.
        unsafe { *effect = answer };
        answer
    }

    /// The helper has the picture follow, for which a failure of its own doesn't matter.
    fn help(&self, f: impl FnOnce(&IDropTargetHelper) -> Result<()>) {
        if let Some(h) = &self.helper {
            _ = f(h);
        }
    }
}

fn pixel(p: &POINTL) -> ((i32, i32), POINT) {
    ((p.x, p.y), POINT { x: p.x, y: p.y })
}

impl IDropTarget_Impl for Hears_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        p: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let (data, (at, p)) = (data.ok()?, pixel(p));
        // SAFETY: Windows passes one, with what the source allows.
        let actions = unsafe { (*effect).0 } & 7;
        self.offered.set(actions);
        let answer = self.answer(Over::Enter { at, formats: formats(data), actions }, effect);
        // SAFETY: the window, the data and the point are there for the call.
        self.help(|h| unsafe { h.DragEnter(self.window, data, &p, answer) });
        Ok(())
    }

    fn DragOver(&self, held: MODIFIERKEYS_FLAGS, p: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let (at, p) = pixel(p);
        // SAFETY: as above.
        let actions = unsafe { (*effect).0 } & 7;
        self.offered.set(actions);
        let answer = self.answer(Over::Move { at, actions, keys: held.0 }, effect);
        // SAFETY: the point is there for the call.
        self.help(|h| unsafe { h.DragOver(&p, answer) });
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.tell(Over::Leave);
        // SAFETY: it takes nothing.
        self.help(|h| unsafe { h.DragLeave() });
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        p: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let (data, (at, p)) = (data.ok()?, pixel(p));
        // SAFETY: as above.
        let actions = unsafe { (*effect).0 } & 7;
        self.offered.set(actions);
        // Read now: it is gone after the call.
        let all = formats(data)
            .into_iter()
            .filter(|f| (self.knows)(*f))
            .filter_map(|f| Some((f, read(data, f as u16)?)))
            .collect();
        let answer = self.answer(Over::Drop { at, actions, data: all }, effect);
        // SAFETY: the data and the point are there for the call.
        self.help(|h| unsafe { h.Drop(data, &p, answer) });
        Ok(())
    }
}
