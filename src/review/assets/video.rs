//! Opt-in, in-memory video sampling. No file paths, audio or external decoders.
use super::*;
use animation::Frame;
use formats::field;

#[derive(Clone, Copy)]
struct Plane<'a> {
    data: &'a [u8],
    stride: isize,
    offset: usize,
}
impl Plane<'_> {
    fn at(&self, x: usize, y: usize) -> Option<i32> {
        let row = self
            .offset
            .checked_add_signed(self.stride.checked_mul(y as isize)?)?;
        Some(i32::from(*self.data.get(row.checked_add(x)?)?))
    }
}

struct Sample {
    frames: Vec<Frame>,
    remaining: usize,
}
impl Sample {
    fn add(
        &mut self,
        size: [usize; 2],
        crop: [usize; 2],
        planes: [Plane<'_>; 3],
        ms: f64,
    ) -> Option<bool> {
        let [w, h] = size;
        if w.min(h) == 0 || w.max(h) > 1024 || !(1.0..=60000.).contains(&ms) {
            return None;
        }
        if w * h * 4 > self.remaining || self.frames.len() >= 240 {
            return Some(false);
        }
        self.remaining -= w * h * 4;
        let [luma, u, v] = planes;
        let mut pixels = egui::ColorImage::new(size, Color32::BLACK);
        for (i, p) in pixels.pixels.iter_mut().enumerate() {
            let x = i % w + crop[0];
            let y = i / w + crop[1];
            let a = 298 * (luma.at(x, y)? - 16);
            let b = u.at(x / 2, y / 2)? - 128;
            let c = v.at(x / 2, y / 2)? - 128;
            let rgb = |n: i32| ((n + 128) >> 8).clamp(0, 255) as u8;
            *p = Color32::from_rgb(
                rgb(a + 409 * c),
                rgb(a - 100 * b - 208 * c),
                rgb(a + 516 * b),
            );
        }
        self.frames.push(Frame {
            pixels: pixels.into(),
            ms,
        });
        Some(true)
    }
}

pub(super) fn decode(data: &[u8], ogg: bool, fields: &mut Fields) -> Option<plot::Plot> {
    let frames = std::panic::catch_unwind(|| {
        let mut out = Sample {
            frames: Vec::new(),
            remaining: settings::current().frame_limit(),
        };
        if ogg {
            theora(data, &mut out)?
        } else {
            mpeg(data, &mut out)?
        }
        Some(out.frames)
    })
    .ok()
    .flatten()?;
    let [w, h] = frames.first()?.pixels.size;
    field(fields, "Video dimensions", &format!("{w} × {h}"));
    field(
        fields,
        "Codec",
        if ogg {
            "Theora"
        } else {
            "MPEG-2 intra pictures only"
        },
    );
    field(fields, "Sampled frames", &frames.len().to_string());
    for (i, frame) in frames.iter().enumerate() {
        let mut hash = Sha256::new();
        for p in &frame.pixels.pixels {
            hash.update(p.to_array());
        }
        field(
            fields,
            &format!("Frame {:03}", i + 1),
            &format!("{:x}", hash.finalize()),
        );
    }
    Some(plot::Plot::Animation(frames))
}

fn mpeg(mut bytes: &[u8], out: &mut Sample) -> Option<()> {
    use mpeg2::video::{DecodeError, IntraDecoder, Parser, Step};
    let mut parser = Parser::with_limit(4 * 1024 * 1024);
    let mut decoder = IntraDecoder::new();
    for _ in 0..4096 {
        if bytes.is_empty() {
            break;
        }
        let Step::Picture(unit) = parser.parse(bytes, true) else {
            break;
        };
        if unit.size == 0 {
            return None;
        }
        let (picture, rest) = bytes.split_at_checked(unit.size)?;
        bytes = rest;
        let (num, den) = unit.sequence.frame_rate;
        let ms = 1000. * f64::from(den) / f64::from(num);
        if !(1.0..=1000.).contains(&ms) {
            return None;
        }
        match decoder.decode(picture) {
            Ok(frame) => {
                let size = [frame.y.width(), frame.y.height()];
                let planes = [frame.y, frame.cb, frame.cr].map(|plane| Plane {
                    data: plane.data(),
                    stride: plane.stride() as isize,
                    offset: 0,
                });
                if !out.add(size, [0, 0], planes, ms)? {
                    break;
                }
            }
            Err(DecodeError::NotIntra) => {
                if let Some(last) = out.frames.last_mut() {
                    if last.ms + ms > 60000. {
                        break;
                    }
                    last.ms += ms
                }
            }
            Err(_) => break,
        }
    }
    Some(())
}

fn theora(mut bytes: &[u8], out: &mut Sample) -> Option<()> {
    use theora_rs::{DecoderContext, HeaderParser, OggPacket, PixelFmt};
    let serial = bytes.get(14..18)?;
    let mut sequence = 0u32;
    let mut packet = Vec::new();
    let mut headers = HeaderParser::new();
    let mut decoder: Option<DecoderContext> = None;
    let mut index = 0;
    let mut ms = 0.;
    for _ in 0..16384 {
        let h = bytes.get(..27)?;
        if &h[..5] != b"OggS\0" {
            return None;
        }
        let start = 27 + usize::from(h[26]);
        let lace = bytes.get(27..start)?;
        let size = start + lace.iter().map(|&v| usize::from(v)).sum::<usize>();
        let (page, rest) = bytes.split_at_checked(size)?;
        bytes = rest;
        if &h[14..18] != serial {
            continue;
        }
        if h[18..22] != sequence.to_le_bytes()
            || (h[5] & 2 != 0) != (sequence == 0)
            || (h[5] & 1 != 0) != !packet.is_empty()
            || media::ogg_checksum(page).to_le_bytes() != h[22..26]
        {
            return None;
        }
        sequence += 1;
        let mut pos = start;
        for &len in lace {
            let end = pos + usize::from(len);
            if packet.len() + usize::from(len)
                > if index < 3 {
                    128 * 1024
                } else {
                    2 * 1024 * 1024
                }
            {
                return None;
            }
            packet.extend_from_slice(&page[pos..end]);
            pos = end;
            if len == 255 {
                continue;
            }
            let op = OggPacket {
                packet: std::mem::take(&mut packet),
                b_o_s: index == 0,
                e_o_s: h[5] & 4 != 0 && pos == size,
                granulepos: -1,
                packetno: index,
            };
            index += 1;
            if let Some(dec) = &mut decoder {
                let info = &headers.info;
                let size = [info.pic_width as usize, info.pic_height as usize];
                if size[0] * size[1] * 4 > out.remaining || out.frames.len() >= 240 {
                    return Some(());
                }
                dec.packetin(&op).ok()?;
                let planes = dec.ycbcr_ref().ok()?.map(|plane| Plane {
                    data: plane.data,
                    stride: plane.stride as isize,
                    offset: plane.data_offset,
                });
                if !out.add(size, [info.pic_x as usize, info.pic_y as usize], planes, ms)? {
                    return Some(());
                }
            } else {
                if index > 3 {
                    return None;
                }
                headers.push(&op).ok()?;
                if index == 1 {
                    let i = &headers.info;
                    if i.frame_width > 1024
                        || i.frame_height > 1024
                        || i.frame_width * i.frame_height > 524288
                        || i.pic_width.min(i.pic_height) == 0
                        || i.pic_x.checked_add(i.pic_width)? > i.frame_width
                        || i.pic_y.checked_add(i.pic_height)? > i.frame_height
                        || i.pixel_fmt != PixelFmt::Pf420
                    {
                        return None;
                    }
                    ms = 1000. * f64::from(i.fps_denominator) / f64::from(i.fps_numerator);
                    if !(1.0..=60000.).contains(&ms) {
                        return None;
                    }
                }
                if headers.is_ready() {
                    decoder = Some(headers.decoder().ok()?)
                }
            }
        }
        if h[5] & 4 != 0 {
            return packet.is_empty().then_some(());
        }
    }
    None
}

#[test]
fn planes_respect_stride_cropping_and_budget() {
    let y = Plane {
        data: &[235, 235, 16, 16],
        offset: 2,
        stride: -2,
    };
    let c = Plane {
        data: &[128],
        offset: 0,
        stride: 1,
    };
    let mut sample = Sample {
        frames: vec![],
        remaining: 16,
    };
    assert_eq!(sample.add([2, 2], [0, 0], [y, c, c], 40.), Some(true));
    let pixels = &sample.frames[0].pixels.pixels;
    assert_eq!(
        pixels,
        [
            Color32::BLACK,
            Color32::BLACK,
            Color32::WHITE,
            Color32::WHITE
        ]
        .as_slice()
    );
    assert_eq!(sample.add([1, 1], [0, 0], [y, c, c], 40.), Some(false));
    assert!(decode(b"OggS", true, &mut Fields::new()).is_none());
    assert!(decode(&[0, 0, 1, 179], false, &mut Fields::new()).is_none());
}

#[test]
fn decodes_constant_intra_picture_and_hashes_frame() {
    // Synthetic example from mpeg2 0.1.0 IntraDecoder documentation (MIT).
    let coded = [
        0, 0, 1, 0xb3, 1, 0, 16, 0x13, 9, 0xc4, 0x23, 0x80, 0, 0, 1, 0xb5, 0x14, 0x8a, 0, 1, 0, 0,
        0, 0, 1, 0, 0, 0x0f, 0xff, 0xf8, 0, 0, 1, 0xb5, 0x8f, 0xff, 0xf3, 0x41, 0x80, 0, 0, 1, 1,
        0x13, 0x34, 0xa5, 0x2a, 0xa2,
    ];
    let mut fields = Fields::new();
    let Some(plot::Plot::Animation(frames)) = decode(&coded, false, &mut fields) else {
        panic!("missing intra frame")
    };
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].pixels.size, [16, 16]);
    assert_eq!(fields["Frame 001"].len(), 64);
    assert!(decode(&coded[..10], false, &mut Fields::new()).is_none());
}
