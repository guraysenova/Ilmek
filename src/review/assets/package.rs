//! In-memory listing only. Entry names are display data, never filesystem paths.
use super::*;
use formats::field;
use std::io::Read;

pub(super) fn archive(data: &[u8], fields: &mut Fields) -> Option<()> {
    if data.starts_with(&[31, 139]) {
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(data)
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > 8 * 1024 * 1024 {
            return None;
        }
        field(
            fields,
            "Gzip first member",
            &format!("{} B · {:x}", bytes.len(), Sha256::digest(&bytes)),
        );
        if bytes.get(257..262) == Some(b"ustar") {
            tar(&bytes, fields)
        } else {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                field(fields, "Text excerpt", text);
            }
            Some(())
        }
    } else {
        tar(data, fields)
    }
}
fn tar(bytes: &[u8], fields: &mut Fields) -> Option<()> {
    visit_tar(bytes, fields, |_, _| Some(()))
}
pub(super) fn visit_tar<'a>(
    mut bytes: &'a [u8],
    fields: &mut Fields,
    mut visit: impl FnMut(&str, &'a [u8]) -> Option<()>,
) -> Option<()> {
    let mut largest = (0, String::new());
    for index in 0..2048 {
        let h = bytes.get(..512)?;
        if h.iter().all(|&v| v == 0) {
            field(fields, "Entries", &index.to_string());
            field(fields, "Largest entry", &largest.1);
            return Some(());
        }
        let number = |v: &[u8]| {
            usize::from_str_radix(std::str::from_utf8(v).ok()?.trim_matches(['\0', ' ']), 8).ok()
        };
        let checksum: usize = h
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    usize::from(b)
                }
            })
            .sum();
        if checksum != number(&h[148..156])? {
            return None;
        }
        let size = number(&h[124..136])?;
        let body = bytes.get(512..)?.get(..size)?;
        let string = |v: &[u8]| {
            String::from_utf8_lossy(v.split(|&b| b == 0).next().unwrap_or_default()).into_owned()
        };
        let mut name = string(&h[..100]);
        let prefix = string(&h[345..500]);
        if !prefix.is_empty() {
            name = format!("{prefix}/{name}")
        }
        let kind = match h[156] {
            0 | b'0' => "file",
            b'5' => "directory",
            b'2' => "symlink",
            b'1' => "link",
            _ => "extension",
        };
        if kind == "file" {
            visit(&name, body)?;
        }
        if size > largest.0 {
            largest = (size, name.clone())
        }
        field(
            fields,
            &format!("Entry · {name}"),
            &format!(
                "{kind} · {size} B · {:x} {}",
                Sha256::digest(body),
                string(&h[157..257])
            ),
        );
        bytes = bytes.get(512 + size.div_ceil(512) * 512..)?;
    }
    None
}

#[test]
fn listing_does_not_follow_paths() {
    let mut bytes = vec![0; 1536];
    bytes[..4].copy_from_slice(b"../x");
    bytes[124..136].copy_from_slice(b"00000000001\0");
    let sum = bytes.iter().map(|&b| usize::from(b)).sum::<usize>() + 256;
    bytes[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut fields = Fields::new();
    assert!(tar(&bytes, &mut fields).is_some());
    assert!(fields.contains_key("Entry · ../x"));
    bytes[0] = 0;
    assert!(tar(&bytes, &mut fields).is_none());
}
