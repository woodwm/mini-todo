use super::*;
use windows::{
    Win32::{
        Foundation::{DV_E_FORMATETC, E_NOTIMPL},
        System::{
            Com::{IAdviseSink, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA},
            Memory::{GMEM_MOVEABLE, GlobalAlloc},
        },
    },
    core::{BOOL, HSTRING, IUnknown},
};

enum Contents {
    Memory(Vec<u8>),
    Storage(IStorage),
}

/// Offers one virtual file, as a mail app does.
#[implement(IDataObject)]
struct Source {
    names: Vec<u8>,
    contents: Contents,
}

fn memory(bytes: &[u8]) -> STGMEDIUM {
    let mut medium = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    };
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
        let start = GlobalLock(block).cast::<u8>();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
        let _ = GlobalUnlock(block);
        medium.u.hGlobal = block;
    }
    medium
}

impl IDataObject_Impl for Source_Impl {
    fn GetData(&self, wanted: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        let wanted = unsafe { &*wanted };
        if wanted.cfFormat == format(CFSTR_FILEDESCRIPTORW) {
            return Ok(memory(&self.names));
        }
        if wanted.cfFormat != format(CFSTR_FILECONTENTS) || wanted.lindex != 0 {
            return Err(DV_E_FORMATETC.into());
        }
        match &self.contents {
            Contents::Memory(bytes) => Ok(memory(bytes)),
            Contents::Storage(storage) => {
                let mut medium = STGMEDIUM {
                    tymed: TYMED_ISTORAGE.0 as u32,
                    ..Default::default()
                };
                medium.u.pstg = std::mem::ManuallyDrop::new(Some(storage.clone()));
                Ok(medium)
            }
        }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryGetData(&self, wanted: *const FORMATETC) -> HRESULT {
        if unsafe { (*wanted).cfFormat } == format(CFSTR_FILEDESCRIPTORW) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(
        &self,
        _: *const FORMATETC,
        _: *const STGMEDIUM,
        _: BOOL,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }
    fn DAdvise(
        &self,
        _: *const FORMATETC,
        _: u32,
        _: Ref<IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

fn names(names: &[&str]) -> Vec<u8> {
    let mut group = (names.len() as u32).to_le_bytes().to_vec();
    for name in names {
        let mut entry = vec![0; 72];
        entry.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        entry.resize(592, 0);
        group.extend(entry);
    }
    group
}

fn drop_on(events: &Events, source: Source, allowed: DROPEFFECT) -> DROPEFFECT {
    let target: IDropTarget = Target {
        hwnd: HWND::default(),
        events: events.clone(),
        accepted: Cell::new(false),
        helper: None,
    }
    .into();
    let data: IDataObject = source.into();
    let mut effect = allowed;
    unsafe {
        target
            .DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect)
            .unwrap();
        if effect == DROPEFFECT_NONE {
            target.DragLeave().unwrap();
        } else {
            effect = allowed;
            target
                .Drop(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect)
                .unwrap();
        }
    }
    effect
}

fn deliver(source: Source) -> Message {
    let (events, received) = async_channel::unbounded();
    let allowed = DROPEFFECT(DROPEFFECT_COPY.0 | 2);
    assert_eq!(drop_on(&events, source, allowed), DROPEFFECT_COPY);
    let (event, _) = received.try_recv().unwrap();
    assert!(matches!(event, FileDropEvent::Entered { .. }));
    let (event, delivery) = received.try_recv().unwrap();
    assert!(matches!(event, FileDropEvent::Submit { .. }));
    delivery.unwrap().try_recv().unwrap()
}

fn write(storage: &IStorage, name: &str, bytes: &[u8]) {
    let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
    unsafe {
        let stream = storage
            .CreateStream(&HSTRING::from(name), mode, 0, 0)
            .unwrap();
        stream
            .Write(bytes.as_ptr().cast(), bytes.len() as u32, None)
            .ok()
            .unwrap();
    }
}

#[test]
fn classic_outlook_message_arrives_without_its_attachments() {
    let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
    let subject: Vec<u8> = "Review".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let storage = unsafe {
        let memory = CreateILockBytesOnHGlobal(None, true).unwrap();
        StgCreateDocfileOnILockBytes(&memory, mode, 0).unwrap()
    };
    write(&storage, "__properties_version1.0", &[0; 32]);
    write(&storage, "__substg1.0_0037001F", &subject);
    write(&storage, "__substg1.0_1000001E", b"Read the draft.");
    let attachment = unsafe {
        storage
            .CreateStorage(&HSTRING::from("__attach_version1.0_#00000000"), mode, 0, 0)
            .unwrap()
    };
    write(&attachment, "__substg1.0_37010102", &[7; 500_000]);
    drop(attachment);
    assert!(without_attachments(&storage).unwrap().len() < 100_000);

    let mail = deliver(Source {
        names: names(&["Review.msg"]),
        contents: Contents::Storage(storage),
    })
    .unwrap();
    assert_eq!(mail.title, "Review");
    assert_eq!(mail.notes, "Read the draft.");
}

#[test]
fn virtual_eml_is_read() {
    let mail = deliver(Source {
        names: names(&["Hello.eml"]),
        contents: Contents::Memory(b"Subject: Hello\r\n\r\nText".to_vec()),
    });
    assert_eq!(mail.unwrap().title, "Hello");
}

#[test]
fn other_drags_are_refused() {
    let source = |list: &[&str]| Source {
        names: names(list),
        contents: Contents::Memory(b"Subject: Hello\r\n\r\nText".to_vec()),
    };
    assert_eq!(
        deliver(source(&["a.msg", "b.msg"])).err(),
        Some(ONE_AT_A_TIME)
    );
    assert!(deliver(source(&["report.pdf"])).is_err());

    // Accepting a move would let Outlook delete the message.
    let (events, received) = async_channel::unbounded();
    let effect = drop_on(&events, source(&["a.eml"]), DROPEFFECT(2));
    assert_eq!(effect, DROPEFFECT_NONE);
    assert!(received.try_recv().is_err());
}

#[test]
fn storage_is_released_after_reading() {
    let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
    let storage = unsafe {
        let memory = CreateILockBytesOnHGlobal(None, true).unwrap();
        StgCreateDocfileOnILockBytes(&memory, mode, 0).unwrap()
    };
    let object: IUnknown = storage.cast().unwrap();
    let count = |object: &IUnknown| unsafe {
        let raw = object.as_raw();
        let vtable = object.vtable();
        (vtable.AddRef)(raw);
        (vtable.Release)(raw)
    };
    let before = count(&object);
    let _ = deliver(Source {
        names: names(&["a.msg"]),
        contents: Contents::Storage(storage.clone()),
    });
    assert_eq!(count(&object), before);
}
