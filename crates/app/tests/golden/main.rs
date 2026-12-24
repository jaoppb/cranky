//! Golden tests of the built-in modules (#549): every module of the matrix drawn by the render
//! pipeline, with no compositor, under fake signals and the pinned font.

pub mod case;
pub mod compare;
pub mod gallery;
pub mod inputs;
pub mod matrix;
pub mod render;
pub mod scene;
pub mod signals;
pub mod support;

#[cfg(test)]
mod gallery_tests;
#[cfg(test)]
mod harness_tests;
#[cfg(test)]
mod matrix_tests;
#[cfg(test)]
mod reference_tests;
