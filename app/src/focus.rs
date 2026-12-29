//! Linux reactivation. The desktop lock is still the only instance authority.
//! One same-user connection means "show". No payload or commands are accepted.
use creance::lifecycle::Environment;
use creance_vm::private::current_uid;
use glib::{ControlFlow, IOCondition};
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::{io, path::Path};

fn address(env: &Environment) -> io::Result<SocketAddrUnix> {
    // Directory identity survives aliases and config replacement. Different
    // config names still contend for app.lock but must not show the wrong UI.
    let dir = std::fs::metadata(env.profile())?;
    let mut hash = DefaultHasher::new();
    Path::new(env.config_path()).file_name().hash(&mut hash);
    let name = format!(
        "creance.focus.{}.{:x}.{:x}.{:x}",
        current_uid(),
        dir.dev(),
        dir.ino(),
        hash.finish()
    );
    // No path length constraints on the profile and no stale file after a crash.
    Ok(SocketAddrUnix::new_abstract_name(name.as_bytes())?)
}

fn socket() -> io::Result<OwnedFd> {
    Ok(net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?)
}

// Linux abstract sockets do not enforce filesystem permissions. Check both
// ends, including the case where someone else claimed our name before startup.
fn same_user(peer: &OwnedFd) -> bool {
    net::sockopt::socket_peercred(peer).is_ok_and(|cred| cred.uid.as_raw() == current_uid())
}

pub(crate) fn request(env: &Environment) -> io::Result<()> {
    let peer = socket()?;
    net::connect(&peer, &address(env)?)?;
    if !same_user(&peer) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

pub(crate) fn listen(env: &Environment) -> io::Result<OwnedFd> {
    let listener = socket()?;
    net::bind(&listener, &address(env)?)?;
    net::listen(&listener, 8)?;
    Ok(listener)
}

pub(crate) fn watch(listener: OwnedFd, show: impl Fn() + 'static) -> glib::SourceId {
    // GTK's event loop wakes only when a connection arrives.
    glib::source::unix_fd_add_local(listener.as_raw_fd(), IOCondition::IN, move |_, ready| {
        if !ready.contains(IOCondition::IN) {
            return ControlFlow::Break;
        }
        match net::accept_with(&listener, SocketFlags::CLOEXEC) {
            Ok(peer) if same_user(&peer) => show(),
            Ok(_) | Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {}
            Err(err) => {
                eprintln!("creance: 窗口唤回监听已停止 ({err})");
                return ControlFlow::Break;
            }
        }
        ControlFlow::Continue
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn only_the_matching_desktop_wakes_and_closing_releases_its_address() {
        let root = std::env::temp_dir().join(format!("desktop-focus-{}", creance_vm::token()));
        let profile = |path: &str| Environment::from_config(root.join(path).to_str().unwrap());
        let first = profile("first/config.json");
        let second = profile("second/config.json");
        let _first_lock = first.desktop_lock().unwrap();
        let _second_lock = second.desktop_lock().unwrap();
        let listener = listen(&first).unwrap();
        assert!(listen(&first).is_err());
        assert!(request(&second).is_err());
        assert!(request(&profile("first/alternate.json")).is_err());
        // A click during webview startup is queued until the main loop takes over.
        request(&profile("first/./config.json")).unwrap();
        let shown = Rc::new(Cell::new(false));
        let received = shown.clone();
        let source = watch(listener, move || received.set(true));
        glib::MainContext::default().iteration(false);
        assert!(shown.get());
        source.remove();
        assert!(request(&first).is_err());
        assert!(listen(&first).is_ok());
        assert!(!Path::new(first.config_path()).exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
