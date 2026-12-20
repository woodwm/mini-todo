//! One length-prefixed request and response per local stream. The caller supplies
//! a trusted desktop profile directory, never a path from an IPC message.
use socket2::{Domain, SockAddr, Socket, Type};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAX_REQUEST: usize = 2 * 1024 * 1024;
pub(super) const MAX_RESPONSE: usize = 16 * 1024 * 1024;
const FRAME_TIME: Duration = Duration::from_secs(4);
const RESPONSE_TIME: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeError {
    Unavailable,
    /// The request may already have reached the desktop. Never blindly resend.
    Interrupted,
}

fn private_dir(dir: &Path, create: bool) -> io::Result<PathBuf> {
    let ipc = dir.join(".ipc");
    for path in [dir, ipc.as_path()] {
        if create && path == ipc {
            #[cfg(unix)]
            let created = {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(&ipc)
            };
            #[cfg(windows)]
            let created = fs::create_dir(&ipc);
            if let Err(e) = created
                && e.kind() != ErrorKind::AlreadyExists
            {
                return Err(e);
            }
        }
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_dir() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid takes no arguments and has no preconditions.
            let uid = unsafe { libc::geteuid() };
            let forbidden = if path == dir { 0o022 } else { 0o077 };
            if meta.uid() != uid || meta.mode() & forbidden != 0 {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
        #[cfg(windows)]
        {
            // Inherit the LocalAppData profile ACL, never follow junctions.
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
    }
    Ok(ipc)
}

#[cfg(unix)]
fn is_socket(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::FileTypeExt;
    Ok(fs::symlink_metadata(path)?.file_type().is_socket())
}

#[cfg(windows)]
fn is_socket(path: &Path) -> io::Result<bool> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Storage::FileSystem::{
            FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FileAttributeTagInfo,
            GetFileInformationByHandleEx,
        },
        System::SystemServices::IO_REPARSE_TAG_AF_UNIX,
    };
    let file = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: file stays open and info is a correctly aligned output buffer for this class.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info.ReparseTag == IO_REPARSE_TAG_AF_UNIX)
}

// The listener lease serializes cleanup and rebinding, even while an old
// handler is returning. Never remove a regular file or a symbolic link.
fn remove_socket(path: &Path) -> io::Result<()> {
    match is_socket(path) {
        Ok(true) => fs::remove_file(path),
        Ok(false) => Err(ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn connect(dir: &Path) -> io::Result<Socket> {
    let path = private_dir(dir, false)?.join("s");
    if !is_socket(&path)? {
        return Err(ErrorKind::InvalidInput.into());
    }
    let stream = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    stream.connect_timeout(&SockAddr::unix(path)?, Duration::from_secs(1))?;
    stream.set_nonblocking(true)?;
    Ok(stream)
}

// Sleep until the socket is ready instead of delaying every small buffer
// transfer on macOS. Keep the same deadline even when a peer trickles data.
#[cfg(unix)]
fn wait(stream: &Socket, writing: bool, deadline: Instant) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let mut fd = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: if writing { libc::POLLOUT } else { libc::POLLIN },
        revents: 0,
    };
    let millis = deadline
        .saturating_duration_since(Instant::now())
        .as_millis();
    // SAFETY: fd is one initialized pollfd and the borrowed socket stays open.
    let ready = unsafe { libc::poll(&mut fd, 1, millis.min(i32::MAX as u128) as i32) };
    if ready < 0 {
        let error = io::Error::last_os_error();
        if error.kind() != ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn wait(_: &Socket, _: bool, _: Instant) -> io::Result<()> {
    thread::sleep(Duration::from_millis(2));
    Ok(())
}

// Use one absolute deadline for both the prefix and the body. In particular,
// trickling one byte per timeout cannot occupy the only handler indefinitely.
fn transfer(
    stream: &Socket,
    writing: bool,
    deadline: Instant,
    mut attempt: impl FnMut() -> io::Result<usize>,
) -> io::Result<usize> {
    while Instant::now() < deadline {
        match attempt() {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => wait(stream, writing, deadline)?,
            result => return result,
        }
    }
    Err(ErrorKind::TimedOut.into())
}

fn receive(mut stream: &Socket, limit: usize, timeout: Duration) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut fill = |mut buf: &mut [u8]| -> io::Result<()> {
        while !buf.is_empty() {
            let n = transfer(stream, false, deadline, || stream.read(buf))?;
            buf = &mut buf[n..];
        }
        Ok(())
    };
    let mut header = [0; 4];
    fill(&mut header)?;
    let size = u32::from_be_bytes(header) as usize;
    if size > limit {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; size];
    fill(&mut body)?;
    Ok(body)
}

fn send(mut stream: &Socket, body: &[u8], limit: usize) -> io::Result<()> {
    if body.len() > limit {
        return Err(ErrorKind::InvalidInput.into());
    }
    let deadline = Instant::now() + FRAME_TIME;
    for mut buf in [&(body.len() as u32).to_be_bytes()[..], body] {
        while !buf.is_empty() {
            let n = transfer(stream, true, deadline, || stream.write(buf))?;
            buf = &buf[n..];
        }
    }
    Ok(())
}

pub fn exchange(dir: &Path, request: &[u8]) -> Result<Vec<u8>, ExchangeError> {
    if request.len() > MAX_REQUEST {
        return Err(ExchangeError::Unavailable);
    }
    let stream = connect(dir).map_err(|_| ExchangeError::Unavailable)?;
    send(&stream, request, MAX_REQUEST).map_err(|_| ExchangeError::Interrupted)?;
    receive(&stream, MAX_RESPONSE, RESPONSE_TIME).map_err(|_| ExchangeError::Interrupted)
}

type Server = Arc<Mutex<Option<Socket>>>;

pub struct Listener {
    server: Server,
    path: PathBuf,
    _lease: File,
}

impl Drop for Listener {
    fn drop(&mut self) {
        // No joins: the handler may be waiting for the UI thread dropping us.
        self.server.lock().unwrap_or_else(|e| e.into_inner()).take();
        let _ = remove_socket(&self.path);
    }
}

fn serve(server: Server, handler: impl Fn(Vec<u8>) -> Vec<u8>) {
    loop {
        let accepted = {
            let guard = server.lock().unwrap_or_else(|e| e.into_inner());
            let Some(listener) = guard.as_ref() else {
                return;
            };
            listener.accept()
        };
        let Ok((stream, _)) = accepted else {
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        if stream.set_nonblocking(true).is_err() {
            continue;
        }
        let Ok(request) = receive(&stream, MAX_REQUEST, FRAME_TIME) else {
            continue;
        };
        if server.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            return;
        }
        let _ = send(&stream, &handler(request), MAX_RESPONSE);
    }
}

pub fn listen(
    dir: &Path,
    handler: impl Fn(Vec<u8>) -> Vec<u8> + Send + 'static,
) -> io::Result<Listener> {
    let ipc = private_dir(dir, true)?;
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let lease = options
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(ipc.join("owner"))?;
    lease.try_lock().map_err(|e| match e {
        fs::TryLockError::WouldBlock => io::Error::from(ErrorKind::AddrInUse),
        fs::TryLockError::Error(e) => e,
    })?;
    let path = ipc.join("s");
    let addr = SockAddr::unix(&path)?;
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    socket.set_nonblocking(true)?;
    remove_socket(&path)?;
    socket.bind(&addr)?;
    let listener = Listener {
        server: Arc::new(Mutex::new(None)),
        path,
        _lease: lease,
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&listener.path, fs::Permissions::from_mode(0o600))?;
    }
    socket.listen(8)?;
    *listener.server.lock().unwrap() = Some(socket);
    let server = listener.server.clone();
    thread::Builder::new()
        .name("horizons-ipc".into())
        .spawn(move || serve(server, handler))?;
    Ok(listener)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn profile() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        dir
    }

    #[test]
    fn frames_round_trip_and_listener_has_exclusive_ownership() {
        let dir = profile();
        let path = dir.path();
        assert_eq!(exchange(path, b"request"), Err(ExchangeError::Unavailable));
        let listener = listen(path, |bytes| bytes).unwrap();
        assert!(matches!(listen(path, |bytes|bytes), Err(e) if e.kind()==ErrorKind::AddrInUse));
        let request = vec![42; MAX_REQUEST];
        assert_eq!(exchange(path, &request).unwrap(), request);
        assert_eq!(
            exchange(path, &vec![42; MAX_REQUEST + 1]),
            Err(ExchangeError::Unavailable)
        );
        drop(listener);
        assert_eq!(exchange(path, b"request"), Err(ExchangeError::Unavailable));
        let _again = listen(path, |_| b"new".to_vec()).unwrap();
        assert_eq!(exchange(path, b"request").unwrap(), b"new");
    }

    #[test]
    fn malformed_frame_never_reaches_handler_and_oversize_response_is_ambiguous() {
        let dir = profile();
        let (tx, rx) = mpsc::channel();
        let _listener = listen(dir.path(), move |bytes| {
            tx.send(bytes).unwrap();
            vec![0; MAX_RESPONSE + 1]
        })
        .unwrap();
        let mut bad = connect(dir.path()).unwrap();
        bad.write_all(&u32::MAX.to_be_bytes()).unwrap();
        drop(bad);
        assert_eq!(
            exchange(dir.path(), b"valid"),
            Err(ExchangeError::Interrupted)
        );
        assert_eq!(rx.recv_timeout(FRAME_TIME).unwrap(), b"valid");
    }

    #[test]
    fn stale_socket_is_replaced_but_regular_file_is_preserved() {
        let dir = profile();
        let path = private_dir(dir.path(), true).unwrap().join("s");
        fs::write(&path, b"keep").unwrap();
        assert!(listen(dir.path(), |bytes| bytes).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"keep");
        fs::remove_file(&path).unwrap();
        let stale = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        stale.bind(&SockAddr::unix(&path).unwrap()).unwrap();
        drop(stale);
        let _listener = listen(dir.path(), |bytes| bytes).unwrap();
        assert_eq!(exchange(dir.path(), b"ok").unwrap(), b"ok");
    }

    #[test]
    fn dropping_listener_does_not_wait_for_a_handler() {
        let dir = profile();
        let (entered, waiting) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let listener = listen(dir.path(), move |bytes| {
            entered.send(()).unwrap();
            gate.recv_timeout(FRAME_TIME).unwrap();
            bytes
        })
        .unwrap();
        thread::scope(|scope| {
            let client = scope.spawn(|| exchange(dir.path(), b"done"));
            waiting.recv_timeout(FRAME_TIME).unwrap();
            drop(listener);
            assert_eq!(
                exchange(dir.path(), b"next"),
                Err(ExchangeError::Unavailable)
            );
            release.send(()).unwrap();
            assert_eq!(client.join().unwrap().unwrap(), b"done");
        });
    }

    #[cfg(unix)]
    #[test]
    fn reject_shared_directory_and_symlink_substitution() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = profile();
        let ipc = private_dir(dir.path(), true).unwrap();
        fs::set_permissions(&ipc, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(listen(dir.path(), |bytes| bytes).is_err());
        fs::set_permissions(&ipc, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(dir.path().join("data.db"), ipc.join("s")).unwrap();
        assert!(listen(dir.path(), |bytes| bytes).is_err());
        assert!(ipc.join("s").is_symlink());
    }
}
