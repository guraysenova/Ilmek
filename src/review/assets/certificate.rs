//! Structural X.509 metadata only. No trust decisions or key loading.
use super::*;
use formats::field;
fn item<'a>(data: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (tag, rest) = data.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let len = if first < 128 {
        first as usize
    } else {
        let n = (first & 127) as usize;
        if !(1..=4).contains(&n) {
            return None;
        }
        let (v, remaining) = rest.split_at_checked(n)?;
        rest = remaining;
        v.iter().fold(0usize, |s, b| s * 256 + *b as usize)
    };
    let (value, next) = rest.split_at_checked(len)?;
    *data = next;
    Some((*tag, value))
}
fn expect<'a>(data: &mut &'a [u8], kind: u8) -> Option<&'a [u8]> {
    let (tag, value) = item(data)?;
    (tag == kind).then_some(value)
}
fn name(mut data: &[u8]) -> Option<String> {
    let mut parts = vec![];
    while !data.is_empty() && parts.len() < 32 {
        let mut set = expect(&mut data, 49)?;
        let mut attr = expect(&mut set, 48)?;
        let oid = expect(&mut attr, 6)?;
        let (_, s) = item(&mut attr)?;
        if s.len() > 512 {
            return None;
        }
        let key = match oid {
            [85, 4, 3] => "CN",
            [85, 4, 6] => "C",
            [85, 4, 7] => "L",
            [85, 4, 8] => "ST",
            [85, 4, 10] => "O",
            [85, 4, 11] => "OU",
            _ => "Attribute",
        };
        parts.push(format!("{key}={}", String::from_utf8_lossy(s)));
    }
    Some(parts.join(", "))
}
fn extensions(mut data: &[u8], fields: &mut Fields) -> Option<()> {
    let mut seq = expect(&mut data, 48)?;
    for _ in 0..128 {
        if seq.is_empty() {
            break;
        }
        let mut ext = expect(&mut seq, 48)?;
        if expect(&mut ext, 6)? != [85, 29, 17] {
            continue;
        }
        if ext.first() == Some(&1) {
            item(&mut ext)?;
        }
        let mut blob = expect(&mut ext, 4)?;
        let mut names = expect(&mut blob, 48)?;
        for i in 0..256 {
            if names.is_empty() {
                break;
            }
            let (kind, value) = item(&mut names)?;
            let text = match kind {
                129 | 130 | 134 => String::from_utf8_lossy(value).into_owned(),
                135 if value.len() == 4 => {
                    std::net::Ipv4Addr::from(<[u8; 4]>::try_from(value).ok()?).to_string()
                }
                135 if value.len() == 16 => {
                    std::net::Ipv6Addr::from(<[u8; 16]>::try_from(value).ok()?).to_string()
                }
                _ => continue,
            };
            field(fields, &format!("Alternative name {i:03}"), &text);
        }
    }
    Some(())
}
pub(super) fn inspect(bytes: &[u8], fields: &mut Fields) -> Option<()> {
    if bytes.len() > 1024 * 1024 {
        return None;
    }
    let decoded;
    let der = if bytes.starts_with(b"-----BEGIN") {
        let text = std::str::from_utf8(bytes).ok()?;
        let encoded = text
            .strip_prefix("-----BEGIN CERTIFICATE-----")?
            .split_once("-----END CERTIFICATE-----")?
            .0;
        let raw = encoded.split_whitespace().collect::<String>();
        decoded = scene::base64(&raw)?;
        decoded.as_slice()
    } else {
        bytes
    };
    let mut rest = der;
    let mut cert = expect(&mut rest, 48)?;
    if !rest.is_empty() {
        return None;
    }
    let mut tbs = expect(&mut cert, 48)?;
    expect(&mut cert, 48)?;
    expect(&mut cert, 3)?;
    if tbs.first() == Some(&160) {
        item(&mut tbs)?;
    }
    let serial = expect(&mut tbs, 2)?;
    if serial.len() > 40 {
        return None;
    }
    expect(&mut tbs, 48)?;
    let issuer = name(expect(&mut tbs, 48)?)?;
    let mut validity = expect(&mut tbs, 48)?;
    let (_, from) = item(&mut validity)?;
    let (_, to) = item(&mut validity)?;
    let subject = name(expect(&mut tbs, 48)?)?;
    expect(&mut tbs, 48)?;
    field(
        fields,
        "Certificate",
        "First X.509 record · trust and signature not verified",
    );
    field(fields, "Subject", &subject);
    field(fields, "Issuer", &issuer);
    field(fields, "Valid from", std::str::from_utf8(from).ok()?);
    field(fields, "Valid until", std::str::from_utf8(to).ok()?);
    field(
        fields,
        "Serial",
        &serial
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<String>(),
    );
    field(
        fields,
        "Certificate SHA-256",
        &format!("{:x}", Sha256::digest(der)),
    );
    for _ in 0..3 {
        if tbs.is_empty() {
            break;
        }
        let (tag, data) = item(&mut tbs)?;
        if tag == 163 {
            extensions(data, fields)?
        }
    }
    Some(())
}
#[test]
fn bounded_names() {
    assert_eq!(
        name(&[49, 12, 48, 10, 6, 3, 85, 4, 3, 12, 3, 65, 66, 67]).unwrap(),
        "CN=ABC"
    );
    assert!(inspect(b"-----BEGIN PRIVATE KEY-----", &mut Fields::new()).is_none());
    assert!(item(&mut &[48, 132, 255, 255][..]).is_none());
}
