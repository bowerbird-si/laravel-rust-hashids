//! The integer types Hashids encodes.
//!
//! PHP's `encode()` takes anything and casts it with `(string)`: `1.0` and `true` encode 1, `1.5` and
//! `false` give an empty string. A number here is an integer. A negative one is
//! [`Error::Negative`](crate::Error::Negative), and a float doesn't compile.

pub(crate) mod sealed {
    /// What a number can do for Hashids. Only this crate implements it.
    pub trait Sealed: Copy {
        /// The value as a `u128`, or `None` when it is negative.
        fn to_u128(self) -> Option<u128>;
        /// The value `value` as this type, or `None` when it doesn't fit.
        fn from_u64(value: u64) -> Option<Self>;
    }

    impl Sealed for u128 {
        fn to_u128(self) -> Option<u128> {
            Some(self)
        }

        fn from_u64(value: u64) -> Option<Self> {
            Some(u128::from(value))
        }
    }
}

/// An integer Hashids can encode: every integer type from 8 to 64 bits, signed or unsigned.
///
/// Laravel for Rust models use `i64` ids, so they work without a cast:
///
/// ```
/// use laravel_rust_hashids_core::Hashids;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let hashids = Hashids::new("my salt")?;
/// let hash = hashids.encode_one(42_i64)?;
/// let id: i64 = hashids.decode_one(&hash)?;
/// assert_eq!(id, 42);
/// assert_eq!(hashids.encode(&[1_u32, 2, 3])?, hashids.encode(&[1_i64, 2, 3])?);
/// # Ok(())
/// # }
/// ```
///
/// PHP also takes digit strings of any length. A type wider than 64 bits isn't a number here, so it
/// can't be encoded:
///
/// ```compile_fail
/// let hashids = laravel_rust_hashids_core::Hashids::default();
/// let _ = hashids.encode(&[1_u128, 2]);
/// ```
pub trait Number: sealed::Sealed {}

macro_rules! number {
    ($($type:ty),* $(,)?) => {$(
        impl sealed::Sealed for $type {
            fn to_u128(self) -> Option<u128> {
                u128::try_from(self).ok()
            }

            fn from_u64(value: u64) -> Option<Self> {
                Self::try_from(value).ok()
            }
        }

        impl Number for $type {}
    )*};
}

number!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);
