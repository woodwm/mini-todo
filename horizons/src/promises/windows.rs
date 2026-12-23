//! Outlook drags a message as a virtual file: a name and its contents, with no
//! path. GPUI's drop target accepts paths only, so this one replaces it on the
//! main window and handles both.
use super::{Events, Message, listen, submit};
use crate::{board::Board, email};
use gpui_kit::{App, ExternalPaths, FileDropEvent, Pixels, WeakEntity, Window, point, px};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    ffi::OsString,
    io::{self, Read},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{HGLOBAL, HWND, POINT, POINTL, S_OK},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject,
                IStream, STATFLAG_NONAME, STATSTG, STGM_CREATE, STGM_READWRITE,
                STGM_SHARE_EXCLUSIVE, STGMEDIUM, STREAM_SEEK_SET,
                StructuredStorage::{
                    CreateILockBytesOnHGlobal, IStorage, StgCreateDocfileOnILockBytes,
                },
                TYMED, TYMED_HGLOBAL, TYMED_ISTORAGE, TYMED_ISTREAM,
            },
            DataExchange::RegisterClipboardFormatW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Shell::{
                CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, CLSID_DragDropHelper, DragQueryFileW,
                HDROP, IDataObjectAsyncCapability, IDropTargetHelper,
            },
        },
    },
    core::{HRESULT, Interface, PCWSTR, Ref, implement},
};

const UNDELIVERED: &str =
    "The mail app did not deliver the email. Try saving it as a file and dropping that.";
const ONE_AT_A_TIME: &str = "Drop one email at a time.";

pub fn install(window: &mut Window, cx: &mut App, board: WeakEntity<Board>) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    let target: IDropTarget = Target {
        hwnd,
        events: listen(window, cx, board),
        accepted: Cell::new(false),
        // Draws the dragged item under the pointer. Dropping works without it.
        helper: unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok(),
    }
    .into();
    // GPUI has initialised OLE on this thread and registered its own target.
    // It revokes whichever target is registered when the window closes.
    let replaced = unsafe { RevokeDragDrop(hwnd).and_then(|()| RegisterDragDrop(hwnd, &target)) };
    if let Err(error) = replaced {
        eprintln!("Emails cannot be dropped into Bearing: {error}");
    }
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    events: Events,
    accepted: Cell<bool>,
    helper: Option<IDropTargetHelper>,
}

impl Target {
    fn position(&self, screen: &POINTL) -> gpui_kit::Point<Pixels> {
        let mut at = POINT {
            x: screen.x,
            y: screen.y,
        };
        let dpi = unsafe {
            let _ = ScreenToClient(self.hwnd, &mut at);
            GetDpiForWindow(self.hwnd).max(1)
        };
        let scale = dpi as f32 / 96.;
        point(px(at.x as f32 / scale), px(at.y as f32 / scale))
    }

    fn send(&self, event: FileDropEvent) {
        let _ = self.events.try_send((event, None));
    }

    /// Only ever copies: Outlook deletes a message that was moved.
    fn effect(&self, allowed: DROPEFFECT) -> DROPEFFECT {
        if self.accepted.get() && allowed.contains(DROPEFFECT_COPY) {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }
}

// OLE passes valid pointers for the length of each call, on the window's thread.
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let data = data.ok()?;
        // Some apps refuse to hand over the data itself until the drop.
        self.accepted.set(
            has(data, CF_HDROP.0, TYMED_HGLOBAL)
                || has(data, format(CFSTR_FILEDESCRIPTORW), TYMED_HGLOBAL),
        );
        let chosen = self.effect(unsafe { *effect });
        self.accepted.set(chosen == DROPEFFECT_COPY);
        unsafe { *effect = chosen };
        if self.accepted.get() {
            self.send(FileDropEvent::Entered {
                position: self.position(at),
                paths: ExternalPaths(Default::default()),
            });
        }
        if let Some(helper) = &self.helper {
            let _ = unsafe { helper.DragEnter(self.hwnd, data, &screen(at), chosen) };
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let chosen = self.effect(unsafe { *effect });
        unsafe { *effect = chosen };
        if self.accepted.get() {
            self.send(FileDropEvent::Pending {
                position: self.position(at),
            });
        }
        if let Some(helper) = &self.helper {
            let _ = unsafe { helper.DragOver(&screen(at), chosen) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.accepted.take() {
            self.send(FileDropEvent::Exited);
        }
        if let Some(helper) = &self.helper {
            let _ = unsafe { helper.DragLeave() };
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let data = data.ok()?;
        let chosen = self.effect(unsafe { *effect });
        unsafe { *effect = chosen };
        if let Some(helper) = &self.helper {
            let _ = unsafe { helper.Drop(data, &screen(at), chosen) };
        }
        if self.accepted.take()
            && let Some(sender) = submit(&self.events, self.position(at))
        {
            // The data may not outlive this call.
            let _ = sender.try_send(fetch(data));
        }
        Ok(())
    }
}

fn screen(at: &POINTL) -> POINT {
    POINT { x: at.x, y: at.y }
}

/// Clipboard format numbers fit in 16 bits. Windows returns the same one for a name each time.
fn format(name: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn request(format: u16, index: i32, kinds: TYMED) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: index,
        tymed: kinds.0 as u32,
    }
}

fn has(data: &IDataObject, format: u16, kinds: TYMED) -> bool {
    unsafe { data.QueryGetData(&request(format, -1, kinds)) == S_OK }
}

struct Medium(STGMEDIUM);

impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}

impl Medium {
    fn get(data: &IDataObject, format: u16, index: i32, kinds: TYMED) -> Option<Self> {
        unsafe { data.GetData(&request(format, index, kinds)) }
            .ok()
            .map(Self)
    }

    fn is(&self, kind: TYMED) -> bool {
        self.0.tymed == kind.0 as u32
    }

    fn memory(&self) -> Option<HGLOBAL> {
        self.is(TYMED_HGLOBAL)
            .then_some(unsafe { self.0.u.hGlobal })
            .filter(|memory| !memory.is_invalid())
    }

    fn stream(&self) -> Option<&IStream> {
        self.is(TYMED_ISTREAM)
            .then(|| unsafe { &*self.0.u.pstm }.as_ref())
            .flatten()
    }

    fn storage(&self) -> Option<&IStorage> {
        self.is(TYMED_ISTORAGE)
            .then(|| unsafe { &*self.0.u.pstg }.as_ref())
            .flatten()
    }
}

fn fetch(data: &IDataObject) -> Message {
    // Browser-based apps, such as the new Outlook, download the message only
    // once the target has started an asynchronous operation.
    let operation = data
        .cast::<IDataObjectAsyncCapability>()
        .ok()
        .filter(|o| unsafe { o.GetAsyncMode() }.is_ok_and(|on| on.as_bool()))
        .filter(|o| unsafe { o.StartOperation(None) }.is_ok());
    let message = dropped_file(data).unwrap_or_else(|| virtual_file(data));
    if let Some(operation) = operation {
        let _ = unsafe { operation.EndOperation(HRESULT(0), None, DROPEFFECT_COPY.0) };
    }
    message
}

fn dropped_file(data: &IDataObject) -> Option<Message> {
    let medium = Medium::get(data, CF_HDROP.0, -1, TYMED_HGLOBAL)?;
    let list = HDROP(medium.memory()?.0);
    match unsafe { DragQueryFileW(list, u32::MAX, None) } {
        0 => return None,
        1 => {}
        _ => return Some(Err(ONE_AT_A_TIME)),
    }
    let length = unsafe { DragQueryFileW(list, 0, None) } as usize;
    let mut name = vec![0_u16; length + 1];
    let copied = unsafe { DragQueryFileW(list, 0, Some(&mut name)) } as usize;
    let path = PathBuf::from(OsString::from_wide(&name[..copied]));
    Some(email::read(&path))
}

fn virtual_file(data: &IDataObject) -> Message {
    let names = Medium::get(data, format(CFSTR_FILEDESCRIPTORW), -1, TYMED_HGLOBAL)
        .and_then(|medium| copy(medium.memory()?))
        .ok_or(UNDELIVERED)?;
    let name = only_name(&names)?;
    let kinds = TYMED(TYMED_HGLOBAL.0 | TYMED_ISTREAM.0 | TYMED_ISTORAGE.0);
    let medium = Medium::get(data, format(CFSTR_FILECONTENTS), 0, kinds).ok_or(UNDELIVERED)?;
    if let Some(storage) = medium.storage() {
        // Classic Outlook hands over the .msg as an open compound file.
        let bytes = without_attachments(storage).map_err(|_| UNDELIVERED)?;
        return email::from_reader(bytes.as_slice());
    }
    email::supported(Path::new(&name))?;
    if let Some(stream) = medium.stream() {
        let _ = unsafe { stream.Seek(0, STREAM_SEEK_SET, None) };
        email::from_reader(Stream(stream))
    } else {
        let bytes = medium.memory().and_then(copy).ok_or(UNDELIVERED)?;
        email::from_reader(bytes.as_slice())
    }
}

/// The file name in a FILEGROUPDESCRIPTORW: a count, then 592-byte entries
/// that each end in a 260-character name.
fn only_name(group: &[u8]) -> Result<OsString, &'static str> {
    let count = group.first_chunk().map(|n| u32::from_le_bytes(*n));
    match count {
        Some(1) => {}
        Some(2..) => return Err(ONE_AT_A_TIME),
        _ => return Err(UNDELIVERED),
    }
    let name: Vec<u16> = group
        .get(4 + 72..4 + 592)
        .ok_or(UNDELIVERED)?
        .as_chunks()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|c| *c != 0)
        .collect();
    Ok(OsString::from_wide(&name))
}

fn copy(memory: HGLOBAL) -> Option<Vec<u8>> {
    unsafe {
        let start = GlobalLock(memory);
        if start.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(start.cast::<u8>(), GlobalSize(memory)).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }
}

/// Copies the message's own properties. Attachments and recipients are nested
/// storages, so large attachments are never transferred.
fn without_attachments(source: &IStorage) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let memory = CreateILockBytesOnHGlobal(None, true)?;
        let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
        let target = StgCreateDocfileOnILockBytes(&memory, mode, 0)?;
        source.CopyTo(Some(&[IStorage::IID]), None, &target)?;
        target.Commit(0)?;
        drop(target);
        let mut stat = STATSTG::default();
        memory.Stat(&mut stat, STATFLAG_NONAME.0 as u32)?;
        // One byte past the limit is enough for the reader to refuse the message.
        let mut bytes = vec![0; stat.cbSize.min(email::MAX_BYTES + 1) as usize];
        let mut read = 0;
        memory.ReadAt(
            0,
            bytes.as_mut_ptr().cast(),
            bytes.len() as u32,
            Some(&mut read),
        )?;
        bytes.truncate(read as usize);
        Ok(bytes)
    }
}

struct Stream<'a>(&'a IStream);

impl Read for Stream<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let size = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let mut read = 0;
        unsafe {
            self.0
                .Read(buffer.as_mut_ptr().cast(), size, Some(&mut read))
        }
        .ok()
        .map_err(io::Error::other)?;
        Ok(read as usize)
    }
}

#[cfg(test)]
mod tests;
