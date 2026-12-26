use super::*;
use std::sync::Arc;
pub(super) fn analyse(samples: &[u8], channels: usize) -> Option<Arc<egui::ColorImage>> {
    const N: usize = 128;
    const W: usize = 256;
    let step = channels.checked_mul(2)?;
    let frames = samples.len().checked_div(step)?;
    if frames < N {
        return None;
    }
    let mut output = egui::ColorImage::new([W, N / 2], Color32::BLACK);
    let mut coeff = [[0f32; 2]; N];
    let mut window = [0f32; N];
    for (i, c) in coeff.iter_mut().enumerate() {
        let (s, t) = (std::f32::consts::TAU * i as f32 / N as f32).sin_cos();
        *c = [s, t];
        window[i] = (1. - t) * 0.5;
    }
    for x in 0..W {
        let offset = x * (frames - N) / (W - 1);
        let values: [f32; N] = std::array::from_fn(|n| {
            let i = (offset + n) * step;
            window[n] * i16::from_le_bytes([samples[i], samples[i + 1]]) as f32 / 32768.
        });
        for k in 0..N / 2 {
            let (mut re, mut im) = (0., 0.);
            for (n, v) in values.iter().enumerate() {
                let [s, c] = coeff[n * k % N];
                re += v * c;
                im -= v * s
            }
            let power: f32 = (re * re + im * im) / 1024.;
            let level = (1. + power.max(1.0e-8_f32).log10() / 8.).clamp(0., 1.);
            output[(x, N / 2 - 1 - k)] = Color32::from_rgb(
                (level * 380.) as u8,
                (level * level * 215.) as u8,
                (level * (1. - level) * 750.) as u8,
            );
        }
    }
    Some(Arc::new(output))
}
#[test]
fn silent_and_non_silent() {
    let mut samples = [0u8; 256];
    let silent = analyse(&samples, 1).unwrap();
    samples[129] = 127;
    assert_ne!(silent.pixels, analyse(&samples, 1).unwrap().pixels)
}
