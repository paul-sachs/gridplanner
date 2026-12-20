// Under `rune dev`, dx hot-patches only the binary's own crate, so hot builds compile the app's
// modules into the binary instead of linking the library. Other builds are unchanged.
#[cfg(feature = "hot")]
#[path = "lib.rs"]
#[allow(dead_code)]
mod app;
#[cfg(feature = "hot")]
#[allow(unused_imports)]
use app::*;

fn main() {
    #[cfg(feature = "hot")]
    app::start();
    #[cfg(not(feature = "hot"))]
    gridplanner::start();
}
