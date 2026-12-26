//! Deterministic gravity-mode Particle Designer preview with procedural round particles.
use super::*;
use formats::field;
use quick_xml::{events::Event, Reader};
pub(super) fn emit(root: &Path, src: &Source, data: &[u8], f: &mut Fields) -> Option<plot::Plot> {
    if data.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut r = Reader::from_reader(data);
    let mut props = BTreeMap::new();
    let mut valid = false;
    let mut texture = None;
    for _ in 0..2048 {
        match r.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag.len() > 64 {
                    return None;
                }
                if tag == "particleEmitterConfig" {
                    valid = true
                }
                for a in e.attributes().take(12).flatten() {
                    if a.value.len() > 200 || a.key.as_ref().len() > 64 {
                        continue;
                    }
                    let key = String::from_utf8_lossy(a.key.as_ref());
                    let raw = std::str::from_utf8(&a.value).ok()?;
                    if tag == "texture" && key == "name" {
                        if !raw.contains([':', '?', '#']) {
                            texture = Some(raw.to_owned())
                        }
                    } else if let Ok(n) = raw.parse::<f32>() {
                        if !n.is_finite() || n.abs() > 1e6 {
                            return None;
                        }
                        let name = format!("{tag}.{key}");
                        field(f, &format!("Emitter · {name}"), raw);
                        props.insert(name, n);
                    }
                }
            }
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => (),
        }
    }
    let get = |key: &str, default: f32| props.get(key).copied().unwrap_or(default);
    if !valid || get("emitterType.value", 0.) != 0. {
        return None;
    }
    let life = get("particleLifeSpan.value", get("particleLifespan.value", 0.));
    if !(0.01..=120.).contains(&life) {
        return None;
    }
    let count = get("maxParticles.value", 64.).clamp(1., 256.) as usize;
    let speed = get("speed.value", 20.);
    let variance = get("speedVariance.value", 0.);
    let gravity = egui::vec2(get("gravity.x", 0.), get("gravity.y", 0.));
    let size = get("startParticleSize.value", 6.).max(0.);
    let mut end = get("finishParticleSize.value", size);
    if end < 0. {
        end = size
    }
    let rgba = |key: &str| {
        ["red", "green", "blue", "alpha"]
            .map(|channel| get(&format!("{key}.{channel}"), 1.).clamp(0., 1.))
    };
    let first = rgba("startColor");
    let last = rgba("finishColor");
    let angle = get("angle.value", 90.);
    let spread = get("angleVariance.value", 0.);
    let scale = 90.
        / ((speed.abs() + variance.abs()) * life
            + 0.5 * gravity.length() * life * life
            + size.max(end))
        .max(1.);
    if let Some(name) = texture {
        let status = src
            .related(&name)
            .and_then(|s| s.bytes(root, 2).ok())
            .map(|b| format!("{} B · {:x}", b.len(), Sha256::digest(&b)))
            .unwrap_or_else(|| "Missing or blocked texture".into());
        field(f, &format!("Resource · {name}"), &status);
    }
    field(f,"Particle simulation","One steady-state lifetime · gravity only · round particles · up to 256 · no texture sampling");
    field(
        f,
        "Sample emission per second",
        &format!("{:.2}", count as f32 / life),
    );
    let mut frames = vec![];
    for frame in 0..32 {
        let mut image = egui::ColorImage::new([192, 192], Color32::TRANSPARENT);
        for i in 0..count {
            let phase = (frame as f32 / 32. + i as f32 / count as f32).fract();
            let t = phase * life;
            let theta = (angle + spread * ((i * 37 % 101) as f32 / 50. - 1.)).to_radians();
            let velocity = egui::vec2(theta.cos(), theta.sin())
                * (speed + variance * ((i * 71 % 101) as f32 / 50. - 1.));
            let pos = (velocity * t + gravity * (0.5 * t * t)) * scale;
            let radius = ((size + (end - size) * phase) * scale * 0.5)
                .clamp(0., 12.)
                .round() as i32;
            if radius == 0 {
                continue;
            }
            let [r, g, b, a]: [u8; 4] =
                std::array::from_fn(|j| ((first[j] + phase * (last[j] - first[j])) * 255.) as u8);
            let ink = Color32::from_rgba_unmultiplied(r, g, b, a);
            for y in -radius..=radius {
                for x in -radius..=radius {
                    if x * x + y * y > radius * radius {
                        continue;
                    }
                    let (u, v) = (96 + x + pos.x.round() as i32, 96 + y - pos.y.round() as i32);
                    if (0..192).contains(&u) && (0..192).contains(&v) {
                        image[(u as usize, v as usize)] = ink
                    }
                }
            }
        }
        frames.push(animation::Frame {
            pixels: std::sync::Arc::new(image),
            ms: life as f64 * 1000. / 32.,
        })
    }
    Some(plot::Plot::Animation(frames))
}
#[test]
fn gravity_is_bounded() {
    let data=br#"<particleEmitterConfig><particleLifeSpan value="1"/><maxParticles value="4"/><speed value="12"/><gravity x="0" y="-2"/></particleEmitterConfig>"#;
    let mut f = Fields::new();
    let plot::Plot::Animation(frames) =
        emit(Path::new("."), &Source::Absent, data, &mut f).unwrap()
    else {
        panic!()
    };
    assert_eq!(frames.len(), 32);
    assert_ne!(frames[0].pixels.pixels, frames[3].pixels.pixels);
    assert!(emit(Path::new("."), &Source::Absent, b"<!DOCTYPE doc>", &mut f).is_none());
}
