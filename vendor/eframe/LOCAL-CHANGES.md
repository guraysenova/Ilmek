Ilmek uses eframe 0.31.1 from crates.io under Apache-2.0.
Upstream source is at https://github.com/emilk/egui/tree/0.31.1/crates/eframe.

The only Rust change is in src/native/epi_integration.rs. Initialize is_first_frame
from the requested root viewport visibility so post_rendering does not force a
hidden dashboard onto the screen at login. Remove the Cargo patch when the
upstream renderer respects the initial visibility setting.
