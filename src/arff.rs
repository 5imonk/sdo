use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// Numeric ARFF table: last column is the class label.
pub struct ArffTable {
    pub n_rows: usize,
    pub n_features: usize,
    pub features: Vec<f64>,
    pub labels: Vec<i64>,
}

pub fn load_arff(path: &Path) -> Result<ArffTable> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let reader = BufReader::new(file);
    let mut in_data = false;
    let mut n_features: Option<usize> = None;
    let mut features = Vec::new();
    let mut labels = Vec::new();
    let mut n_rows = 0usize;

    for (line_no, line) in reader.lines().enumerate() {
        let line = line.with_context(|| format!("{}:{}", path.display(), line_no + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('%') {
            continue;
        }
        if !in_data {
            if trimmed.eq_ignore_ascii_case("@data") {
                in_data = true;
            }
            continue;
        }
        let mut cols: Vec<f64> = Vec::new();
        for part in trimmed.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let v: f64 = part.parse().with_context(|| {
                format!("{}:{}: not a number: {part}", path.display(), line_no + 1)
            })?;
            cols.push(v);
        }
        if cols.len() < 2 {
            bail!(
                "{}:{}: expected at least one feature and a class",
                path.display(),
                line_no + 1
            );
        }
        let class = cols.pop().unwrap();
        let n_cols = cols.len();
        match n_features {
            None => n_features = Some(n_cols),
            Some(n) if n != n_cols => bail!(
                "{}:{}: expected {n} features, got {n_cols}",
                path.display(),
                line_no + 1
            ),
            Some(_) => {}
        }
        features.extend(cols);
        labels.push(class.round() as i64);
        n_rows += 1;
    }

    if !in_data {
        bail!("{}: missing @data section", path.display());
    }
    if n_rows == 0 {
        bail!("{}: no data rows", path.display());
    }
    Ok(ArffTable {
        n_rows,
        n_features: n_features.unwrap(),
        features,
        labels,
    })
}

/// Min-max each feature column into `[0, 1]`, matching `RandomUnitSquare`.
/// A constant column becomes `0.5`. Labels are unchanged.
pub fn scale_features_unit_box(table: &mut ArffTable) {
    let d = table.n_features;
    if d == 0 || table.n_rows == 0 {
        return;
    }
    let mut min = vec![f64::INFINITY; d];
    let mut max = vec![f64::NEG_INFINITY; d];
    for row in table.features.chunks_exact(d) {
        for (j, &v) in row.iter().enumerate() {
            min[j] = min[j].min(v);
            max[j] = max[j].max(v);
        }
    }
    for row in table.features.chunks_exact_mut(d) {
        for (j, v) in row.iter_mut().enumerate() {
            let span = max[j] - min[j];
            *v = if span > 0.0 {
                (*v - min[j]) / span
            } else {
                0.5
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_features_unit_box_minmax_and_constant() {
        let mut table = ArffTable {
            n_rows: 3,
            n_features: 3,
            features: vec![
                0.0, 10.0, 5.0, //
                2.0, 30.0, 5.0, //
                4.0, 20.0, 5.0,
            ],
            labels: vec![0, 1, 0],
        };
        let labels = table.labels.clone();
        scale_features_unit_box(&mut table);
        assert_eq!(table.labels, labels);
        assert_eq!(
            table.features,
            vec![
                0.0, 0.0, 0.5, //
                0.5, 1.0, 0.5, //
                1.0, 0.5, 0.5,
            ]
        );
    }
}
