//! Sample local coordinates from legacy Blender MVert arrays. Only trust the
//! layout when the file's SDNA defines a leading float co[3] field.
struct Dna<'a> {
    bytes: &'a [u8],
    pos: usize,
    big: bool,
}
impl<'a> Dna<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let data = self.bytes.get(self.pos..)?.get(..n)?;
        self.pos += n;
        Some(data)
    }
    fn word(&mut self) -> Option<usize> {
        let b = self.take(2)?.try_into().ok()?;
        Some(usize::from(if self.big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        }))
    }
    fn count(&mut self, tag: &[u8]) -> Option<usize> {
        self.pos = self.pos.next_multiple_of(4);
        if self.take(tag.len())? != tag {
            return None;
        }
        let b = self.take(4)?.try_into().ok()?;
        let count = if self.big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        };
        (count <= 65536).then_some(count as usize)
    }
    fn strings(&mut self, tag: &[u8]) -> Option<Vec<&'a [u8]>> {
        let n = self.count(tag)?;
        (0..n)
            .map(|_| {
                let len = self
                    .bytes
                    .get(self.pos..)?
                    .iter()
                    .take(1024)
                    .position(|&v| v == 0)?;
                Some(&self.take(len + 1)?[..len])
            })
            .collect()
    }
    fn vertex_layout(&mut self) -> Option<(usize, usize)> {
        let names = self.strings(b"SDNANAME")?;
        let types = self.strings(b"TYPE")?;
        self.pos = self.pos.next_multiple_of(4);
        if self.take(4)? != b"TLEN" {
            return None;
        }
        let sizes = (0..types.len())
            .map(|_| self.word())
            .collect::<Option<Vec<_>>>()?;
        for index in 0..self.count(b"STRC")? {
            let ty = self.word()?;
            let count = self.word()?;
            if *types.get(ty)? == b"MVert" && count > 0 {
                let stride = sizes[ty];
                let field = self.word()?;
                return ((12..=128).contains(&stride)
                    && *types.get(field)? == b"float"
                    && sizes[field] == 4
                    && *names.get(self.word()?)? == b"co[3]")
                    .then_some((index, stride));
            }
            self.take(count * 4)?;
        }
        None
    }
}

pub(super) fn vertices(
    dna: &[u8],
    big: bool,
    blocks: &[(usize, usize, &[u8])],
) -> Option<Vec<[f32; 3]>> {
    let (id, stride) = Dna {
        bytes: dna,
        pos: 0,
        big,
    }
    .vertex_layout()?;
    let mut points = Vec::new();
    for &(ty, n, data) in blocks {
        if ty != id || n == 0 || n.checked_mul(stride)? != data.len() {
            continue;
        }
        for record in data.chunks_exact(stride).step_by(n.div_ceil(8192)) {
            let mut point = [0f32; 3];
            for (v, b) in point.iter_mut().zip(record.chunks_exact(4)) {
                let bytes = b.try_into().ok()?;
                *v = if big {
                    f32::from_be_bytes(bytes)
                } else {
                    f32::from_le_bytes(bytes)
                };
            }
            if point.iter().all(|v| v.is_finite() && v.abs() < 1e15) {
                points.push(point)
            }
            if points.len() == 8192 {
                return Some(points);
            }
        }
    }
    (!points.is_empty()).then_some(points)
}

#[test]
fn layout_must_describe_coordinates() {
    let dna=b"SDNANAME\x01\0\0\0co[3]\0\0\0TYPE\x02\0\0\0float\0MVert\0TLEN\x04\0\x0c\0STRC\x01\0\0\0\x01\0\x01\0\0\0\0\0";
    let data = [1f32, 2., 3.].map(f32::to_le_bytes).concat();
    let blocks = [(0, 1, data.as_slice())];
    assert_eq!(vertices(dna, false, &blocks).unwrap(), vec![[1., 2., 3.]]);
    assert!(vertices(dna, true, &blocks).is_none());
    assert!(vertices(&dna[..dna.len() - 1], false, &blocks).is_none());
    assert!(vertices(dna, false, &[(0, usize::MAX, &data)]).is_none());
}
