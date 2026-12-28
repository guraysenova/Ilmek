//! Bounded, uncompressed big-endian AIFF and AU to in-memory PCM WAVE.
//! The original stream remains the source for byte and hash comparisons.
fn number(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(at..)?.get(..4)?.try_into().ok()?) as usize)
}
fn sample_rate(data: &[u8]) -> Option<u32> {
    let exponent = u16::from_be_bytes(data.get(..2)?.try_into().ok()?);
    let mantissa = u64::from_be_bytes(data.get(2..10)?.try_into().ok()?);
    let shift = 16446u16.checked_sub(exponent)?;
    if !(44..=63).contains(&shift) || mantissa >> 63 != 1 {
        return None;
    }
    let value = mantissa >> shift;
    (value <= 384000 && value << shift == mantissa).then_some(value as u32)
}
pub(super) fn wave(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(b".snd") {
        let start = number(bytes, 4)?;
        let len = number(bytes, 8)?;
        if start < 24 {
            return None;
        }
        let samples = bytes.get(start..)?;
        let samples = if len == u32::MAX as usize {
            samples
        } else {
            samples.get(..len)?
        };
        let bits = match number(bytes, 12)? {
            2 => 8,
            3 => 16,
            4 => 24,
            5 => 32,
            _ => return None,
        };
        let rate = number(bytes, 16)?;
        let channels = number(bytes, 20)?;
        if !(1..=32).contains(&channels)
            || !(1..=384000).contains(&rate)
            || samples.is_empty()
            || samples.len() > 32 * 1024 * 1024
            || samples.len() % (channels * bits / 8) != 0
        {
            return None;
        }
        return pcm(samples, channels as u16, rate as u32, bits as u16);
    }
    if !bytes.starts_with(b"FORM") || bytes.get(8..12)? != b"AIFF" {
        return None;
    }
    let mut rest = bytes.get(8..)?.get(..number(bytes, 4)?)?.get(4..)?;
    let (mut comm, mut sound) = (None, None);
    for _ in 0..4096 {
        if rest.is_empty() {
            break;
        }
        let size = number(rest, 4)?;
        let body = rest.get(8..)?.get(..size)?;
        match rest.get(..4)? {
            b"COMM" => comm = Some(body),
            b"SSND" => sound = Some(body.get(8..)?.get(number(body, 0)?..)?),
            _ => (),
        }
        rest = rest.get(8..)?.get(size..)?.get(size % 2..)?;
    }
    let c = comm?;
    let channels = u16::from_be_bytes(c.get(..2)?.try_into().ok()?);
    let frames = number(c, 2)?;
    let bits = u16::from_be_bytes(c.get(6..8)?.try_into().ok()?);
    if !(1..=32).contains(&channels) || !matches!(bits, 8 | 16 | 24 | 32) || frames == 0 {
        return None;
    }
    let rate = sample_rate(c.get(8..)?)?;
    let stride = channels * (bits / 8);
    let length = frames.checked_mul(usize::from(stride))?;
    if length > 32 * 1024 * 1024 {
        return None;
    }
    let samples = sound?.get(..length)?;
    pcm(samples, channels, rate, bits)
}
fn pcm(samples: &[u8], channels: u16, rate: u32, bits: u16) -> Option<Vec<u8>> {
    let length = samples.len();
    let stride = channels * (bits / 8);
    let mut wav = Vec::with_capacity(45 + length);
    wav.extend(b"RIFF");
    wav.extend((36 + length as u32 + (length % 2) as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    wav.extend(channels.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * u32::from(stride)).to_le_bytes());
    wav.extend(stride.to_le_bytes());
    wav.extend(bits.to_le_bytes());
    wav.extend(b"data");
    wav.extend((length as u32).to_le_bytes());
    if bits == 8 {
        wav.extend(samples.iter().map(|v| v ^ 128));
    } else {
        for word in samples.chunks_exact(usize::from(bits / 8)) {
            wav.extend(word.iter().rev().copied());
        }
    }
    if length % 2 == 1 {
        wav.push(0)
    }
    Some(wav)
}
#[test]
fn pcm_and_truncated_headers() {
    let data=b"FORM\0\0\0\x32AIFFCOMM\0\0\0\x12\0\x01\0\0\0\x02\0\x10\x40\x0e\xac\x44\0\0\0\0\0\0SSND\0\0\0\x0c\0\0\0\0\0\0\0\0\x80\0\x7f\xff";
    let wav = wave(data).unwrap();
    assert_eq!(&wav[24..28], &44100u32.to_le_bytes());
    assert_eq!(&wav[44..], &[0, 128, 255, 127]);
    for i in 0..data.len() {
        assert!(wave(&data[..i]).is_none())
    }
}

#[test]
fn sun_pcm() {
    let mut data = b".snd".to_vec();
    for n in [24u32, 4, 3, 8000, 1] {
        data.extend(n.to_be_bytes());
    }
    data.extend([0, 1, 0, 2]);
    assert_eq!(&wave(&data).unwrap()[44..], &[1, 0, 2, 0]);
    data.pop();
    assert!(wave(&data).is_none());
}

// FSB5 version 1, one uncompressed signed 16-bit sample, no extension chunks.
pub(super) fn bank(data: &[u8]) -> Option<Vec<u8>> {
    let le =
        |i: usize| Some(u32::from_le_bytes(data.get(i..)?.get(..4)?.try_into().ok()?) as usize);
    if !data.starts_with(b"FSB5") || le(4)? != 1 || le(8)? != 1 || le(12)? != 8 || le(24)? != 2 {
        return None;
    }
    let flags = u64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    if flags & 1 != 0 || (flags >> 7) & 0x7ffffff != 0 {
        return None;
    }
    let rate = [
        4000u32, 8000, 11000, 11025, 16000, 22050, 24000, 32000, 44100, 48000, 96000,
    ]
    .get(((flags >> 1) & 15) as usize)
    .copied()?;
    let channels = match (flags >> 5) & 3 {
        0 => 1u16,
        1 => 2,
        _ => return None,
    };
    let frames = (flags >> 34) as usize;
    let size = frames.checked_mul(2 * usize::from(channels))?;
    if size == 0 || size > 16 * 1024 * 1024 {
        return None;
    }
    let pcm = data
        .get(68..)?
        .get(le(16)?..)?
        .get(..le(20)?)?
        .get(..size)?;
    pcm16(pcm, channels, rate)
}
pub(super) fn pcm16(pcm: &[u8], channels: u16, rate: u32) -> Option<Vec<u8>> {
    let size = pcm.len();
    if size == 0 || size > 16 * 1024 * 1024 || !(1..=2).contains(&channels) || rate > 384000 {
        return None;
    }
    let mut wav = b"RIFF".to_vec();
    wav.extend((size as u32 + 36).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    wav.extend(channels.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2 * u32::from(channels)).to_le_bytes());
    wav.extend((channels * 2).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((size as u32).to_le_bytes());
    wav.extend(pcm);
    Some(wav)
}
#[test]
fn single_pcm_bank() {
    let mut bank_bytes = b"FSB5".to_vec();
    for n in [1u32, 1, 8, 0, 4, 2] {
        bank_bytes.extend(n.to_le_bytes());
    }
    bank_bytes.resize(60, 0);
    bank_bytes.extend(((2u64 << 34) | 16).to_le_bytes());
    bank_bytes.extend([0, 0, 1, 0]);
    let wav = bank(&bank_bytes).unwrap();
    assert_eq!(&wav[44..], [0, 0, 1, 0]);
    assert_eq!(&wav[24..28], 44100u32.to_le_bytes());
    bank_bytes[60] |= 1;
    assert!(bank(&bank_bytes).is_none());
}
