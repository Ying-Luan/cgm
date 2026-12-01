//! Authentication of socket callers and requests.

use std::{io, os::unix::net::UnixStream};

use nix::{
    sys::socket::{getsockopt, sockopt::PeerCredentials},
    unistd::Uid,
};

use crate::types::Request;

/// Obtain credentials supplied by the kernel at connection time.
///
/// # Arguments
///
/// * `stream` - Connected Unix socket whose credentials are queried.
///
/// # Returns
///
/// The kernel-reported UID of the process on the other end of the socket.
pub(crate) fn connection_uid(stream: &UnixStream) -> io::Result<Uid> {
    getsockopt(stream, PeerCredentials)
        .map(|credentials| Uid::from_raw(credentials.uid()))
        .map_err(io::Error::from)
}

/// Request-level permission category.
enum Action {
    /// Read basic daemon status.
    ReadStatus,
    /// Administer the daemon and its job records.
    Manage,
    /// Use daemon business operations.
    Use,
}

impl From<&Request> for Action {
    fn from(request: &Request) -> Self {
        match request {
            Request::Status => Self::ReadStatus,
            Request::Stop { .. } | Request::Delete { .. } => Self::Manage,
            Request::Submit { .. }
            | Request::Rerun { .. }
            | Request::Hold { .. }
            | Request::Release { .. }
            | Request::Cancel { .. }
            | Request::List { .. }
            | Request::Info { .. }
            | Request::Log { .. } => Self::Use,
        }
    }
}

/// Request action and connection identities used for authorization.
pub(crate) struct Access {
    /// Permission category for this request.
    action: Action,
    /// Daemon UID.
    daemon: Uid,
    /// Client UID.
    caller: Uid,
}

impl Access {
    /// Create a new access context.
    ///
    /// # Arguments
    ///
    /// * `request` - Request to classify.
    /// * `daemon` - Effective UID of the daemon.
    /// * `caller` - Effective UID of the client.
    ///
    /// # Returns
    ///
    /// An access context for the request and connection identities.
    pub(crate) fn new(request: &Request, daemon: Uid, caller: Uid) -> Self {
        Self {
            action: Action::from(request),
            daemon,
            caller,
        }
    }

    /// Get the client UID.
    ///
    /// # Returns
    ///
    /// The effective UID of the client.
    pub(crate) fn caller(&self) -> Uid {
        self.caller
    }

    /// Check request-level access; job-level checks remain with handlers.
    ///
    /// # Returns
    ///
    /// Whether the request is authorized, or a permission error.
    pub(crate) fn authorize(&self) -> Result<(), String> {
        let allowed = match self.action {
            Action::ReadStatus => true,
            Action::Manage => self.caller.is_root() || self.daemon == self.caller,
            Action::Use => self.daemon.is_root() || self.daemon == self.caller,
        };
        if allowed {
            Ok(())
        } else {
            Err("Permission denied".to_string())
        }
    }

    /// Whether the caller may read private daemon status.
    ///
    /// # Returns
    ///
    /// Whether the caller may read private status.
    pub(crate) fn can_read_private_status(&self) -> bool {
        self.daemon.is_root() || self.caller == self.daemon || self.caller.is_root()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_uid_is_kernel_supplied() {
        let (a, b) = UnixStream::pair().unwrap();
        assert_eq!(connection_uid(&a).unwrap(), Uid::effective());
        assert_eq!(connection_uid(&b).unwrap(), Uid::effective());
    }

    #[test]
    fn request_access_matrix() {
        let root = Uid::from_raw(0);
        let owner = Uid::from_raw(1000);
        let other = Uid::from_raw(1001);
        // (daemon, caller, status, manage, business)
        let cases = [
            (root, root, true, true, true),     // system: root
            (root, other, true, false, true),   // system: user
            (owner, owner, true, true, true),   // personal: owner
            (owner, root, true, true, false),   // personal: root
            (owner, other, true, false, false), // personal: other user
        ];
        for (daemon, caller, status, manage, business) in cases {
            let requests = [
                (Request::Status, status),
                (Request::Stop { force: false }, manage),
                (
                    Request::List {
                        limit: None,
                        name: None,
                    },
                    business,
                ),
            ];
            for (request, allowed) in requests {
                assert_eq!(
                    Access::new(&request, daemon, caller).authorize().is_ok(),
                    allowed
                );
            }
        }
    }

    #[test]
    fn private_status_access() {
        let root = Uid::from_raw(0);
        let owner = Uid::from_raw(1000);
        let other = Uid::from_raw(1001);
        assert!(Access::new(&Request::Status, owner, root).can_read_private_status());
        assert!(!Access::new(&Request::Status, owner, other).can_read_private_status());
        assert!(Access::new(&Request::Status, owner, owner).can_read_private_status());
        assert!(Access::new(&Request::Status, root, other).can_read_private_status());
    }
}
