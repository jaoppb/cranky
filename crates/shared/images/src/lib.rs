//! Loads, decodes and caches the pictures `ui.image` names by path, URL or embedded name.
//!
//! A script gives `ui.image` a `src`; the render pipeline asks an [`ports::ImageStorePort`] for
//! the pixels. The store never blocks the frame: a source it does not know starts loading on the
//! blocking pool and is reported pending until the load ends.
//!
//! Icons named as icon themes name them are loaded by [`adapters::ThemeIconLoader`].

pub mod adapters;
pub mod domain;
pub mod ports;
