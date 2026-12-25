// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, Value};
use hyscribe_testkit::unhex;

use crate::pixels::Pixels;
use crate::subsizes::{SubSize, registered_image_subsizes};

/// A file of the upload corpus (`reference/uploads/corpus.sh`).
pub(crate) fn corpus(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/corpus/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|err| panic!("{path}: {err}"))
}

/// A hostile case (`reference/uploads/hostile.py`), also a fuzz seed.
pub(crate) fn hostile(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/hostile/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|err| panic!("{path}: {err}"))
}

/// The `kind` lines of `uploads.tsv` (`reference/uploads/golden.sh`): each
/// corpus file and PHP's serialized answer.
pub(crate) fn golden(kind: &str) -> Vec<(String, Vec<u8>)> {
    include_str!("../tests/golden/uploads.tsv")
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            (fields.next() == Some(kind)).then(|| {
                (
                    fields.next().unwrap().to_string(),
                    unhex(fields.next().unwrap()),
                )
            })
        })
        .collect()
}

/// The default install's sizes.
pub(crate) fn sizes() -> Vec<SubSize> {
    let option = |name: &str| {
        let value: &[u8] = match name {
            "thumbnail_size_w" | "thumbnail_size_h" => b"150",
            "thumbnail_crop" => b"1",
            "medium_size_w" | "medium_size_h" => b"300",
            "medium_large_size_w" => b"768",
            "medium_large_size_h" => b"0",
            "large_size_w" | "large_size_h" => b"1024",
            _ => b"",
        };
        value.to_vec()
    };
    registered_image_subsizes(&option, &[])
}

/// `meta` with its `filesize` entries emptied.
pub(crate) fn blank(value: &Value) -> Value {
    match value {
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|(k, v)| match k {
                    Key::String(s) if s == b"filesize" => (k.clone(), Value::Null),
                    _ => (k.clone(), blank(v)),
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// PSNR in dB and the mean SSIM over 8 by 8 windows, of the grey levels.
pub(crate) fn similarity(a: &Pixels, b: &Pixels) -> (f64, f64) {
    // Over mid grey, where there is alpha.
    let over = |v: f64, a: u8| v * f64::from(a) / 255.0 + 128.0 * (1.0 - f64::from(a) / 255.0);
    let grey = |p: &Pixels| -> Vec<f64> {
        p.data
            .chunks(p.channels)
            .map(|px| match *px {
                [l] => f64::from(l),
                [l, a] => over(f64::from(l), a),
                [r, g, b] => 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b),
                [r, g, b, a, ..] => over(
                    0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b),
                    a,
                ),
                [] => 0.0,
            })
            .collect()
    };
    let (x, y) = (grey(a), grey(b));
    let mse = x.iter().zip(&y).map(|(p, q)| (p - q).powi(2)).sum::<f64>() / x.len() as f64;
    let psnr = if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0 * 255.0 / mse).log10()
    };
    let (w, h) = (a.width as usize, a.height as usize);
    let (c1, c2) = ((0.01 * 255.0f64).powi(2), (0.03 * 255.0f64).powi(2));
    let mut total = (0.0, 0);
    for wy in (0..h.saturating_sub(7)).step_by(4) {
        for wx in (0..w.saturating_sub(7)).step_by(4) {
            let at = |v: &[f64], i: usize| v[(wy + i / 8) * w + wx + i % 8];
            let n = 64.0;
            let (mx, my) = (
                (0..64).map(|i| at(&x, i)).sum::<f64>() / n,
                (0..64).map(|i| at(&y, i)).sum::<f64>() / n,
            );
            let vx = (0..64).map(|i| (at(&x, i) - mx).powi(2)).sum::<f64>() / n;
            let vy = (0..64).map(|i| (at(&y, i) - my).powi(2)).sum::<f64>() / n;
            let cov = (0..64)
                .map(|i| (at(&x, i) - mx) * (at(&y, i) - my))
                .sum::<f64>()
                / n;
            total.0 += ((2.0 * mx * my + c1) * (2.0 * cov + c2))
                / ((mx * mx + my * my + c1) * (vx + vy + c2));
            total.1 += 1;
        }
    }
    (
        psnr,
        if total.1 == 0 {
            1.0
        } else {
            total.0 / f64::from(total.1)
        },
    )
}
