//! Compare only the displayed subset. Avoid inferring moves from duplicate values.
use super::*;
use formats::field;
fn unique<'a>(f: &'a Fields, prefix: &str) -> BTreeMap<&'a str, Option<&'a str>> {
    let mut map = BTreeMap::new();
    for (k, v) in f
        .iter()
        .filter(|(k, v)| k.starts_with(prefix) && v.len() < 512 && !v.is_empty())
    {
        map.entry(v.as_str())
            .and_modify(|prev| *prev = None)
            .or_insert(Some(k.as_str()));
    }
    map
}
pub(super) fn compare(sides: &mut [Asset; 2]) {
    let [a, b] = sides;
    if a.unavailable || b.unavailable {
        return;
    }
    let mut summary = Fields::new();
    if let (plot::Plot::Document(x), plot::Plot::Document(y)) = (&a.plot, &b.plot) {
        document::compare(x, y, &mut summary);
    }
    for prefix in ["$/", "Paragraph · ", "Node · "] {
        let before = unique(&a.fields, prefix);
        let after = unique(&b.fields, prefix);
        for (value, from) in before.into_iter().filter_map(|(v, k)| k.map(|k| (v, k))) {
            if let Some(Some(to)) = after.get(value) {
                if from != *to && !a.fields.contains_key(*to) && !b.fields.contains_key(from) {
                    field(&mut summary, &format!("Moved · {from}"), to)
                }
            }
        }
    }
    for (i, f) in [&a.fields, &b.fields].into_iter().enumerate() {
        for (prefix, category) in [
            ("Layer order · ", "layers"),
            ("Named mesh · ", "named meshes"),
            ("3MF part · ", "3MF parts"),
            ("Entry · word/media/", "document images"),
            ("Entry · ppt/media/", "slide images"),
            ("Entry · ppt/slides/slide", "slides"),
            ("Feature ID · ", "map features"),
        ] {
            let other = if i == 0 { &b.fields } else { &a.fields };
            let n = f
                .keys()
                .filter(|k| k.starts_with(prefix) && !other.contains_key(*k))
                .count();
            if n > 0 {
                field(
                    &mut summary,
                    &format!("{} {category}", ["Removed", "Added"][i]),
                    &n.to_string(),
                )
            }
        }
    }
    if let (plot::Plot::Table(x), plot::Plot::Table(y)) = (&a.plot, &b.plot) {
        let old = x.headers.iter().collect::<BTreeSet<_>>();
        let new = y.headers.iter().collect::<BTreeSet<_>>();
        for name in old.symmetric_difference(&new) {
            field(
                &mut summary,
                &format!("Schema · {name}"),
                if old.contains(name) {
                    "Removed column"
                } else {
                    "Added column"
                },
            );
        }
    }
    let level = |s: &Asset| {
        s.fields
            .get("Integrated loudness estimate")?
            .strip_suffix(" LUFS")?
            .parse::<f64>()
            .ok()
    };
    if let (Some(x), Some(y)) = (level(a), level(b)) {
        field(
            &mut summary,
            "Loudness change",
            &format!("{:+.2} LU", y - x),
        );
    }
    for key in ["PDF pages", "Bytes"] {
        if let (Some(left), Some(right)) = (
            a.fields.get(key).and_then(|v| v.parse::<i64>().ok()),
            b.fields.get(key).and_then(|v| v.parse::<i64>().ok()),
        ) {
            if left != right {
                field(
                    &mut summary,
                    &format!("Delta · {key}"),
                    &format!("{:+}", right.saturating_sub(left)),
                )
            }
        }
    }
    if let (plot::Plot::Audio(_, _, left), plot::Plot::Audio(_, _, right)) = (&a.plot, &b.plot) {
        if let (Some(l), Some(r)) = (left.bands.first(), right.bands.first()) {
            let spans = peak_changes(l, left.seconds, r, right.seconds);
            for (n, (start, end)) in spans.into_iter().take(64).enumerate() {
                field(
                    &mut summary,
                    &format!("Peak change {n:02}"),
                    &format!("{start:.3}–{end:.3} s · absolute peak difference over 0.05"),
                );
            }
        }
    }
    for (k, v) in summary {
        field(&mut b.fields, &k, &v)
    }
}
#[test]
fn semantic_schema() {
    let mut pair = [Asset::default(), Asset::default()];
    for (i, text) in ["x,y\n2,3", "y,z\n3,2"].iter().enumerate() {
        pair[i].plot =
            plot::Plot::Table(data::table(text.as_bytes(), b',', &mut pair[i].fields).unwrap());
        field(&mut pair[i].fields, ["$/before", "$/after"][i], "unique");
        field(
            &mut pair[i].fields,
            ["Named mesh · Old · 1", "Named mesh · New · 1"][i],
            "Mesh",
        );
        field(&mut pair[i].fields, "PDF pages", ["2", "4"][i]);
    }
    compare(&mut pair);
    assert_eq!(pair[1].fields["Added named meshes"], "1");
    assert_eq!(pair[1].fields["Removed named meshes"], "1");
    assert_eq!(pair[1].fields["Schema · x"], "Removed column");
    assert_eq!(pair[1].fields["Schema · z"], "Added column");
    assert_eq!(pair[1].fields["Moved · $/before"], "$/after");
    assert_eq!(pair[1].fields["Delta · PDF pages"], "+2");
}

fn peak_changes(a: &[f32], da: f32, b: &[f32], db: f32) -> Vec<(f32, f32)> {
    let mut result = vec![];
    if a.is_empty() || b.is_empty() || !da.is_finite() || !db.is_finite() || da <= 0. || db <= 0. {
        return result;
    }
    let step = (da / a.len() as f32).max(db / b.len() as f32);
    let mut start = None;
    for n in 0..=2048 {
        let t = n as f32 * step;
        let peak = |v: &[f32], d: f32| {
            v.get((t / d * v.len() as f32) as usize)
                .copied()
                .unwrap_or(0.)
        };
        if t < da.max(db) && (peak(a, da) - peak(b, db)).abs() > 0.05 {
            start.get_or_insert(t);
        } else if let Some(first) = start.take() {
            result.push((first, t.min(da.max(db))));
        }
        if t >= da.max(db) {
            break;
        }
    }
    result
}
#[test]
fn sample_rates_compare_in_seconds() {
    assert!(peak_changes(&[1., 1., 0., 0.], 1., &[1., 0.], 1.).is_empty());
    assert_eq!(
        peak_changes(&[1., 1., 0., 0.], 1., &[0., 0.], 1.),
        [(0., 0.5)]
    );
}
