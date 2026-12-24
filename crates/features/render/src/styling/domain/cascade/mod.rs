//! The CSS cascade: orders matched rules by priority, merges their declarations, then resolves
//! inheritance, `em`/`rem` and `var()` for one element.
pub mod declarations;
pub mod declared_length;
pub mod declared_lengths;
pub mod declared_lengths_apply;
pub mod declared_parts;
pub mod declared_style;
pub mod fold;
pub mod grid_ends;
pub mod inherited;
pub mod priority;
pub mod var_substitution;

#[cfg(test)]
mod tests_declared_style;

pub(crate) use declarations::*;
pub(crate) use declared_length::*;
pub(crate) use declared_lengths::*;
pub(crate) use declared_parts::*;
pub(crate) use declared_style::*;
pub use fold::*;
pub(crate) use grid_ends::*;
pub use inherited::*;
pub(crate) use priority::*;
