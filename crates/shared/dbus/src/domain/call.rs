//! A method call that carries arguments.
use super::QualifiedMember;

/// One argument of a method call, with the `DBus` type it is sent as.
#[derive(Debug, Clone, PartialEq)]
pub enum DBusArg {
    /// A signed 64-bit integer (`x`).
    Int64(i64),
    /// A double-precision float (`d`).
    Double(f64),
    /// A string (`s`).
    Str(String),
    /// An object path (`o`); a call with an invalid one fails before it is sent.
    ObjectPath(String),
    /// Any argument wrapped in a variant (`v`), as `Properties.Set` takes its value.
    Variant(Box<Self>),
}

/// A method together with the arguments it is called with.
#[derive(Debug, Clone, PartialEq)]
pub struct MethodCall {
    member: QualifiedMember,
    args: Vec<DBusArg>,
}

impl MethodCall {
    /// The call of `member` with `args`, in order.
    #[must_use]
    pub const fn new(member: QualifiedMember, args: Vec<DBusArg>) -> Self {
        Self { member, args }
    }

    /// The method called.
    #[must_use]
    pub const fn member(&self) -> &QualifiedMember {
        &self.member
    }

    /// The arguments, in the order they are sent.
    #[must_use]
    pub fn args(&self) -> &[DBusArg] {
        &self.args
    }
}
