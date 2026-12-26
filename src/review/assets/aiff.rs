//! Bounded, uncompressed big-endian AIFF to in-memory PCM WAVE.
//! The original stream remains the source for byte and hash comparisons.
fn number(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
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
