//! The shared-parts fixture draws the same in both engines.

use crate::parts::drawn;
use crate::render::{Look, Painter};

#[test]
fn the_rhai_fixture_draws_what_the_lua_one_does() {
    let painter = Painter::new().expect("the pinned font");

    let lua = drawn(&painter, "lua", &Look::at_rest()).expect("the Lua fixture");
    let rhai = drawn(&painter, "rhai", &Look::at_rest()).expect("the Rhai fixture");

    assert!(lua == rhai, "the two fixtures draw different images");
}
