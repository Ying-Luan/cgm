//! Type constructor abstraction.

/// A type constructor applied to an inner type.
pub(crate) trait Hkt {
    /// The resulting type.
    type Of<T>;
}

/// An unwrapped value.
#[derive(Debug)]
pub(crate) struct Identity;

impl Hkt for Identity {
    type Of<T> = T;
}

/// An optional value.
#[derive(Debug, Default)]
pub(crate) struct Optional;

impl Hkt for Optional {
    type Of<T> = Option<T>;
}
