Ilmek uses eframe 0.31.1 from crates.io under Apache-2.0.
Upstream source is at https://github.com/emilk/egui/tree/0.31.1/crates/eframe.

In src/native/epi_integration.rs, initialize is_first_frame
from the requested root viewport visibility so post_rendering does not force a
hidden dashboard onto the screen at login.

In src/native/run.rs on Windows, process due redraws for hidden windows in
about_to_wait. Windows may withhold WM_PAINT while hidden, leaving Show,
Quit and worker events pending. Only explicit restore requests show the app.
Remove each patch once upstream handles the corresponding behavior.
