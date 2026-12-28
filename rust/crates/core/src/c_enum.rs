/// A C enum whose integer values are stored or sent. `from_raw` rejects unknown
/// values; `COUNT` is the number of variants (values must start at 0 for it).
#[macro_export]
macro_rules! c_enum {
    ($(#[$m:meta])* pub enum $name:ident { $($(#[$vm:meta])* $v:ident = $n:expr,)* }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
        #[repr(i32)]
        pub enum $name { $($(#[$vm])* $v = $n,)* }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v,)*];
            pub const COUNT: usize = Self::ALL.len();
            pub fn from_raw(raw: i32) -> Option<Self> {
                match raw { $($n => Some($name::$v),)* _ => None }
            }
        }
    };
}
