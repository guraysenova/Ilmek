//! Read file headers without loading a library or invoking a platform tool.
use super::*;
use formats::field;
pub(super) fn inspect(bytes: &[u8], fields: &mut Fields) -> Option<()> {
    let le = |i: usize| {
        Some(u32::from_le_bytes(
            bytes.get(i..i.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    let short = |i: usize| {
        Some(u16::from_le_bytes(
            bytes.get(i..i.checked_add(2)?)?.try_into().ok()?,
        ))
    };
    if bytes.starts_with(b"MZ") {
        let p = usize::try_from(le(60)?).ok()?;
        if bytes.get(p..p.checked_add(24)?)?.get(..4)? != b"PE\0\0" {
            return None;
        }
        let kind = if short(p + 22)? & 0x2000 != 0 {
            "Windows DLL"
        } else {
            "Windows PE"
        };
        field(fields, "File type", kind);
        field(fields, "Platform", "Windows");
        let arch = match short(p + 4)? {
            0x14c => "x86",
            0x8664 => "x86-64",
            0xaa64 => "ARM64",
            0x1c4 => "ARM",
            _ => "Other",
        };
        field(fields, "Architecture", arch);
        let n = short(p + 6)?;
        field(fields, "Sections", &n.to_string());
        let size = usize::from(short(p + 20)?);
        let table = p.checked_add(24 + size)?;
        let dir = match short(p + 24)? {
            0x10b => 96,
            0x20b => 112,
            _ => return None,
        };
        if size >= 48 {
            field(
                fields,
                "Image version",
                &format!("{}.{}", short(p + 68)?, short(p + 70)?),
            );
            field(
                fields,
                "Minimum OS version",
                &format!("{}.{}", short(p + 64)?, short(p + 66)?),
            );
        }
        if size >= dir + 40 && le(p + 24 + dir - 4)? > 4 {
            let offset = le(p + 24 + dir + 32)? as usize;
            let len = le(p + 24 + dir + 36)? as usize;
            let present = len > 0 && offset > 0 && offset.checked_add(len)? <= bytes.len();
            field(
                fields,
                "Certificate table",
                if present {
                    "Declared · not verified"
                } else {
                    "Absent or invalid"
                },
            );
        }
        for i in 0..usize::from(n.min(256)) {
            let start = table.checked_add(i * 40)?;
            let h = bytes.get(start..start.checked_add(40)?)?;
            let name = String::from_utf8_lossy(&h[..8]);
            field(
                fields,
                &format!("Section {i:03} · {}", name.trim_end_matches('\0')),
                &format!(
                    "{} B on disk · {} B virtual",
                    le(start + 16)?,
                    le(start + 8)?
                ),
            );
        }
    } else if bytes.starts_with(b"\x7fELF") {
        let big = match bytes.get(5)? {
            1 => false,
            2 => true,
            _ => return None,
        };
        let word = |i| short(i).map(|n| if big { n.swap_bytes() } else { n });
        let (kind, at) = match bytes.get(4)? {
            1 => ("ELF32", 48),
            2 => ("ELF64", 60),
            _ => return None,
        };
        field(fields, "File type", kind);
        field(
            fields,
            "Architecture",
            match word(18)? {
                3 => "x86",
                62 => "x86-64",
                40 => "ARM",
                183 => "ARM64",
                243 => "RISC-V",
                _ => "Other",
            },
        );
        field(fields, "Sections", &word(at)?.to_string());
        field(fields, "ELF type", &word(16)?.to_string());
        field(
            fields,
            "Platform",
            match bytes[7] {
                0 => "System V ABI",
                3 => "Linux",
                9 => "FreeBSD",
                12 => "OpenBSD",
                _ => "Other ELF ABI",
            },
        );
    } else if matches!(le(0)?, 0xfeedface | 0xfeedfacf) {
        field(
            fields,
            "File type",
            if le(0)? == 0xfeedface {
                "Mach-O 32"
            } else {
                "Mach-O 64"
            },
        );
        field(
            fields,
            "Architecture",
            match le(4)? {
                7 => "x86",
                0x1000007 => "x86-64",
                12 => "ARM",
                0x100000c => "ARM64",
                _ => "Other",
            },
        );
        field(fields, "Load commands", &le(16)?.to_string());
        field(fields, "Platform", "Mach-O");
        let mut at = if le(0)? == 0xfeedface { 28 } else { 32 };
        for _ in 0..le(16)?.min(1024) {
            let id = le(at)?;
            let size = le(at + 4)? as usize;
            if size < 8 || at.checked_add(size)? > bytes.len() {
                return None;
            }
            if id == 0x1d && size >= 16 {
                let start = le(at + 8)? as usize;
                let len = le(at + 12)? as usize;
                if len > 0 && start.checked_add(len)? <= bytes.len() {
                    field(fields, "Code signature", "Declared · not verified")
                }
            }
            if id == 0x32 && size >= 24 {
                field(
                    fields,
                    "Platform",
                    match le(at + 8)? {
                        1 => "macOS",
                        2 => "iOS",
                        3 => "tvOS",
                        4 => "watchOS",
                        _ => "Other Apple platform",
                    },
                );
                let ver = le(at + 12)?;
                field(
                    fields,
                    "Minimum OS version",
                    &format!("{}.{}.{}", ver >> 16, (ver >> 8) & 255, ver & 255),
                );
            }
            at += size;
        }
    } else {
        return None;
    }
    Some(())
}
#[test]
fn bounded_headers() {
    let mut b = [0u8; 64];
    b[..6].copy_from_slice(b"\x7fELF\x02\x01");
    b[18] = 183;
    let mut fields = Fields::new();
    inspect(&b, &mut fields).unwrap();
    assert_eq!(fields["Architecture"], "ARM64");
    b[..2].copy_from_slice(b"MZ");
    b[60..].fill(255);
    assert!(inspect(&b, &mut fields).is_none());
}

#[test]
fn apple_commands() {
    let mut d = [0; 80];
    for (offset, n) in [
        (0, 0xfeedfacfu32),
        (16, 2),
        (32, 0x32),
        (36, 24),
        (40, 1),
        (44, 0x0d0200),
        (56, 0x1d),
        (60, 16),
        (64, 72),
        (68, 8),
    ] {
        d[offset..offset + 4].copy_from_slice(&n.to_le_bytes())
    }
    let mut f = Fields::new();
    inspect(&d, &mut f).unwrap();
    assert_eq!(f["Minimum OS version"], "13.2.0");
    assert!(f.contains_key("Code signature"));
}
