// One logical Ogg stream, mapping family zero. Reject gaps instead of synthesizing lost audio.
use opus_decoder::OpusDecoder;

use super::media::ogg_checksum as checksum;
pub(super) fn wave(mut data: &[u8]) -> Option<(Vec<u8>, bool)> {
    let serial = data.get(14..18)?;
    let mut packet = Vec::new();
    let mut stream: Option<Stream> = None;
    let mut count = 0;
    for seq in 0u32..32768 {
        let header = data.get(..27)?;
        let flags = header[5];
        if &header[..5] != b"OggS\0"
            || &header[14..18] != serial
            || header[18..22] != seq.to_le_bytes()
            || flags & !7 != 0
            || (flags & 2 != 0) != (seq == 0)
            || (flags & 1 != 0) != !packet.is_empty()
        {
            return None;
        }
        let end = 27 + usize::from(header[26]);
        let lace = data.get(27..end)?;
        let n = end + lace.iter().map(|&x| usize::from(x)).sum::<usize>();
        let page = data.get(..n)?;
        if checksum(page).to_le_bytes() != header[22..26] {
            return None;
        }
        let mut pos = end;
        let before = stream.as_ref().map_or(0, |s| s.pcm.len());
        for &l in lace {
            let len = usize::from(l);
            if packet.len() + len > if count == 1 { 262144 } else { 8192 } {
                return None;
            }
            packet.extend_from_slice(&page[pos..pos + len]);
            pos += len;
            if l == 255 {
                continue;
            }
            match count {
                0 => stream = Some(Stream::new(&packet)?),
                1 => {
                    if !packet.starts_with(b"OpusTags") || packet.len() < 16 {
                        return None;
                    }
                }
                _ => {
                    let audio = stream.as_mut()?;
                    if audio.append(&packet)? {
                        return audio.finish(None, true);
                    }
                }
            }
            count += 1;
            packet.clear();
        }
        data = data.get(n..)?;
        if flags & 4 != 0 {
            if !packet.is_empty() || count < 3 {
                return None;
            }
            let frames =
                usize::try_from(u64::from_le_bytes(header[6..14].try_into().ok()?)).ok()?;
            let stream = stream?;
            if frames.checked_mul(stream.channels * 2)? < before {
                return None;
            }
            return stream.finish(Some(frames), false);
        }
    }
    None
}

pub(super) struct Stream {
    decoder: OpusDecoder,
    channels: usize,
    skip: usize,
    gain: f32,
    pcm: Vec<u8>,
    samples: Vec<i16>,
}
impl Stream {
    pub(super) fn new(packet: &[u8]) -> Option<Self> {
        if packet.len() != 19
            || !packet.starts_with(b"OpusHead\x01")
            || packet[18] != 0
            || !matches!(packet[9], 1 | 2)
        {
            return None;
        }
        let channels = usize::from(packet[9]);
        Some(Self {
            channels,
            decoder: OpusDecoder::new(48000, channels).ok()?,
            skip: usize::from(u16::from_le_bytes([packet[10], packet[11]])),
            gain: 10f32.powf(f32::from(i16::from_le_bytes([packet[16], packet[17]])) / 5120.),
            pcm: Vec::new(),
            samples: vec![0; channels * OpusDecoder::MAX_FRAME_SIZE_48K],
        })
    }
    pub(super) fn append(&mut self, packet: &[u8]) -> Option<bool> {
        if packet.is_empty() || packet.len() > 8192 {
            return None;
        }
        let frames = self.decoder.decode(packet, &mut self.samples, false).ok()?;
        for &v in self.samples.get(..frames * self.channels)? {
            self.pcm
                .extend_from_slice(&((f32::from(v) * self.gain).round() as i16).to_le_bytes());
        }
        Some(self.pcm.len() >= (self.skip + 60 * 48000) * self.channels * 2)
    }
    pub(super) fn finish(&self, frames: Option<usize>, limited: bool) -> Option<(Vec<u8>, bool)> {
        let stride = self.channels * 2;
        let end = if limited {
            self.skip + 60 * 48000
        } else {
            frames.unwrap_or(self.pcm.len() / stride)
        };
        Some((
            super::aiff::pcm16(
                self.pcm.get(self.skip * stride..end.checked_mul(stride)?)?,
                self.channels as u16,
                48000,
            )?,
            limited,
        ))
    }
}

#[test]
fn trims_silent_packet_and_checks_integrity() {
    let mut stream = vec![];
    for (i, p) in [
        b"OpusHead\x01\x01\x10\0\x80\xbb\0\0\0\0\0".as_slice(),
        b"OpusTags\0\0\0\0\0\0\0\0",
        b"\xf8\xff\xfe",
    ]
    .iter()
    .enumerate()
    {
        let mut page = b"OggS".to_vec();
        page.resize(27, 0);
        page[5] = [2, 0, 4][i];
        if i == 2 {
            page[6..14].copy_from_slice(&900u64.to_le_bytes());
        }
        page[18] = i as u8;
        page[26] = 1;
        page.push(p.len() as u8);
        page.extend_from_slice(p);
        let crc = checksum(&page);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        stream.extend(page);
    }
    let (waveform, limited) = wave(&stream).unwrap();
    assert!(!limited);
    assert_eq!(waveform.len(), 44 + 884 * 2);
    *stream.last_mut().unwrap() ^= 1;
    assert!(wave(&stream).is_none());
}
