//! Rust port of vinkla/hashids: encode integers into short salted strings and decode them back, with named connections, a manager and facade functions for Laravel for Rust.
//!
//! Upstream: <https://github.com/vinkla/laravel-hashids>
//!
//! ```
//! assert_eq!(laravel_rust_hashids::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_hashids::version().is_empty());
/// ```
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
