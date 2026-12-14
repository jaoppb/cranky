//! Brightness: tracks the backlights of the machine, publishes their level to modules subscribed
//! to `brightness` and carries out the requests those modules make to change it.
pub mod adapters;
pub mod domain;
pub mod ports;
