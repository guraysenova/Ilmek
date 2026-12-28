//! 7-Zip with a plain header and independent Copy folders. Never extract to disk.
use super::*;
struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }
    fn tag(&mut self, n: u8) -> Option<()> {
        (self.bytes(1)?[0] == n).then_some(())
    }
    fn size(&mut self) -> Option<usize> {
        let first = self.bytes(1)?[0];
        let n = first.leading_ones() as usize;
        let mut value = 0u64;
        for (i, &b) in self.bytes(n)?.iter().enumerate() {
            value |= u64::from(b) << (8 * i)
        }
        if n < 8 {
            value |= u64::from(first & (127 >> n)) << (8 * n)
        }
        usize::try_from(value).ok()
    }
    fn checksums(&mut self, n: usize) -> Option<Vec<u32>> {
        let mut sums = vec![];
        if self.0.first() == Some(&10) {
            self.tag(10)?;
            self.tag(1)?;
            for _ in 0..n {
                sums.push(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?));
            }
        }
        Some(sums)
    }
}
fn crc(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}
pub(super) fn entries(data: &[u8]) -> Option<Vec<(String, &[u8])>> {
    let mut src = Input(data.strip_prefix(b"7z\xbc\xaf\x27\x1c")?);
    src.bytes(2)?;
    let start_crc = u32::from_le_bytes(src.bytes(4)?.try_into().ok()?);
    let start = src.bytes(20)?;
    if crc(start) != start_crc {
        return None;
    }
    let mut start = Input(start);
    let mut packed = Input(
        src.bytes(usize::try_from(u64::from_le_bytes(start.bytes(8)?.try_into().ok()?)).ok()?)?,
    );
    let size = usize::try_from(u64::from_le_bytes(start.bytes(8)?.try_into().ok()?)).ok()?;
    if size > 1024 * 1024 {
        return None;
    }
    let mut header = Input(src.bytes(size)?);
    if crc(header.0) != u32::from_le_bytes(start.bytes(4)?.try_into().ok()?) {
        return None;
    }
    header.tag(1)?;
    header.tag(4)?;
    header.tag(6)?;
    let skip = header.size()?;
    packed.bytes(skip)?;
    let count = header.size()?;
    if !(1..=1024).contains(&count) {
        return None;
    }
    header.tag(9)?;
    let mut files = vec![];
    for _ in 0..count {
        files.push(packed.bytes(header.size()?)?)
    }
    let packed_crc = header.checksums(count)?;
    header.tag(0)?;
    header.tag(7)?;
    header.tag(11)?;
    if header.size()? != count {
        return None;
    }
    header.tag(0)?;
    for _ in 0..count {
        if header.size()? != 1 {
            return None;
        }
        header.tag(1)?;
        header.tag(0)?;
    }
    header.tag(12)?;
    for file in &files {
        if header.size()? != file.len() {
            return None;
        }
    }
    let unpacked_crc = header.checksums(count)?;
    header.tag(0)?;
    if header.0.first() == Some(&8) {
        header.tag(8)?;
        header.tag(0)?;
    }
    header.tag(0)?;
    header.tag(5)?;
    if header.size()? != count {
        return None;
    }
    let mut names = vec![];
    loop {
        let id = header.bytes(1)?[0];
        if id == 0 {
            break;
        }
        let n = header.size()?;
        let mut property = Input(header.bytes(n)?);
        match id {
            17 => {
                property.tag(0)?;
                let mut current = vec![];
                if property.0.len() % 2 != 0 {
                    return None;
                }
                for word in property.0.chunks_exact(2) {
                    let code = u16::from_le_bytes([word[0], word[1]]);
                    if code == 0 {
                        let name = String::from_utf16(&current).ok()?;
                        if !archive::safe(&name) || names.len() >= count || names.contains(&name) {
                            return None;
                        }
                        names.push(name);
                        current.clear();
                    } else {
                        if current.len() >= 200 {
                            return None;
                        }
                        current.push(code);
                    }
                }
                if !current.is_empty() {
                    return None;
                }
            }
            14..=16 => return None,
            _ => {}
        }
    }
    header.tag(0)?;
    if names.len() != count || !header.0.is_empty() {
        return None;
    }
    for (i, bytes) in files.iter().enumerate() {
        let actual = crc(bytes);
        if [packed_crc.get(i), unpacked_crc.get(i)]
            .into_iter()
            .flatten()
            .any(|&v| v != actual)
        {
            return None;
        }
    }
    Some(names.into_iter().zip(files).collect())
}
#[test]
fn plain_copy_directory() {
    let header = [
        1, 4, 6, 0, 1, 9, 3, 0, 7, 11, 1, 0, 1, 1, 0, 12, 3, 0, 0, 5, 1, 17, 5, 0, b'x', 0, 0, 0,
        0, 0,
    ];
    let mut start = 3u64.to_le_bytes().to_vec();
    start.extend((header.len() as u64).to_le_bytes());
    start.extend(crc(&header).to_le_bytes());
    let mut data = b"7z\xbc\xaf\x27\x1c\0\x04".to_vec();
    data.extend(crc(&start).to_le_bytes());
    data.extend(start);
    data.extend(b"abc");
    data.extend(header);
    assert_eq!(entries(&data).unwrap(), vec![("x".to_owned(), &b"abc"[..])]);
    data[32 + 3 + 2] ^= 1;
    assert!(entries(&data).is_none());
}
