//! Golden tests of the built-in modules (#549): every module of the matrix drawn by the render
//! pipeline, with no compositor, under fake signals and the pinned font; the composed bar and panel and the pointer states (#566);
//! and the layout invariants (#551).

pub mod case;
pub mod clipping;
pub mod compare;
pub mod composed;
pub mod gallery;
pub mod inputs;
pub mod invariants;
pub mod matrix;
pub mod parts;
pub mod render;
pub mod scene;
pub mod shot;
pub mod signals;
pub mod states;
pub mod support;
pub mod tooltips;
pub mod tree;

#[cfg(test)]
mod composed_tests;
#[cfg(test)]
mod gallery_tests;
#[cfg(test)]
mod harness_tests;
#[cfg(test)]
mod invariants_rows_tests;
#[cfg(test)]
mod invariants_tests;
#[cfg(test)]
mod matrix_tests;
#[cfg(test)]
mod parts_tests;
#[cfg(test)]
mod pointer_tests;
#[cfg(test)]
mod reference_tests;
#[cfg(test)]
mod token_tests;
