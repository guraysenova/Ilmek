//! Desktop regression check for hidden Windows redraws. No repositories or settings are used.
use eframe::egui::{Context, ViewportCommand};
use std::{
    sync::mpsc::{channel, Receiver},
    thread,
    time::Duration,
};

struct Probe(Receiver<ViewportCommand>);

impl eframe::App for Probe {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if let Ok(command) = self.0.try_recv() {
            eprintln!("Received {command:?}");
            ctx.send_viewport_cmd(command);
        }
    }
}

fn main() -> eframe::Result<()> {
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(15));
        eprintln!("Timed out waiting for hidden window events");
        std::process::exit(1);
    });
    eframe::run_native(
        "Ilmek tray regression check",
        Default::default(),
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            let (tx, rx) = channel();
            thread::spawn(move || {
                use ViewportCommand::{Close, Visible};
                for command in [Visible(false), Visible(true), Visible(false), Close] {
                    thread::sleep(Duration::from_millis(700));
                    if tx.send(command).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            Ok(Box::new(Probe(rx)))
        }),
    )
}
