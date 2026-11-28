//! Linux abstract socket shared by clients and daemon startup.

use std::{
    io,
    os::{
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixListener, UnixStream},
    },
};

use crate::constants::SOCKET_NAME;

/// Bind before daemon startup performs any filesystem or database side effects.
///
/// # Returns
///
/// An exclusive listener on the fixed abstract address, retained for daemon lifetime.
pub(crate) fn bind() -> io::Result<UnixListener> {
    UnixListener::bind_addr(&SocketAddr::from_abstract_name(SOCKET_NAME)?)
}

/// Connect to the daemon.
///
/// # Returns
///
/// A stream without owner authentication.
pub(crate) fn connect() -> io::Result<UnixStream> {
    UnixStream::connect_addr(&SocketAddr::from_abstract_name(SOCKET_NAME)?)
}

/// Check socket occupancy without sending any request or trusting its owner.
///
/// # Returns
///
/// Whether a connection succeeds.
pub(crate) fn occupied() -> bool {
    SocketAddr::from_abstract_name(SOCKET_NAME)
        .and_then(|address| UnixStream::connect_addr(&address))
        .is_ok()
}
