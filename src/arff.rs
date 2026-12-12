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

/// Per-column min and max of an unscaled table.
pub fn feature_span(table: &ArffTable) -> (Vec<f64>, Vec<f64>) {
    feature_span_prefix(table, table.n_rows)
}

/// Min/max of the first `n_rows` rows. Used so a later test slice does not leak into the scale.
pub fn feature_span_prefix(table: &ArffTable, n_rows: usize) -> (Vec<f64>, Vec<f64>) {
    let d = table.n_features;
    let mut min = vec![f64::INFINITY; d];
    let mut max = vec![f64::NEG_INFINITY; d];
    if d == 0 {
        return (min, max);
    }
    let n = n_rows.min(table.n_rows);
    for row in table.features[..n * d].chunks_exact(d) {
        for (j, &v) in row.iter().enumerate() {
            min[j] = min[j].min(v);
            max[j] = max[j].max(v);
        }
    }
    (min, max)
}

/// Scale row-major features with a previously computed span. A constant column becomes `0.5`.
pub fn apply_unit_box(features: &mut [f64], n_features: usize, min: &[f64], max: &[f64]) {
    if n_features == 0 {
        return;
    }
    for row in features.chunks_exact_mut(n_features) {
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

/// Min-max each feature column into `[0, 1]`, matching `RandomUnitSquare`.
/// A constant column becomes `0.5`. Labels are unchanged.
pub fn scale_features_unit_box(table: &mut ArffTable) {
    let (min, max) = feature_span(table);
    apply_unit_box(&mut table.features, table.n_features, &min, &max);
}

/// Initial-observer ARFF. The last column is the class. An attribute named
/// `time` or `timestamp` is not a feature; its first-row value is `t0`.
pub struct InitialArff {
    pub n_rows: usize,
    pub n_features: usize,
    pub features: Vec<f64>,
    /// One timestamp per row when the file names a time column.
    pub times: Option<Vec<f64>>,
}

pub fn load_initial_arff(path: &Path) -> Result<InitialArff> {
    let text = std::fs::read_to_string(path).with_context(|| format!("open {}", path.display()))?;
    parse_initial_arff(&text).with_context(|| path.display().to_string())
}

pub fn parse_initial_arff(text: &str) -> Result<InitialArff> {
    let mut in_data = false;
    let mut names: Vec<String> = Vec::new();
    let mut features = Vec::new();
    let mut times = Vec::new();
    let mut n_rows = 0usize;
    let mut n_features: Option<usize> = None;
    let mut saw_time = false;

    for (line_no, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('%') {
            continue;
        }
        if !in_data {
            if trimmed.eq_ignore_ascii_case("@data") {
                in_data = true;
                continue;
            }
            if let Some(name) = attribute_name(trimmed) {
                names.push(name);
            }
            continue;
        }
        let cols: Vec<f64> = trimmed
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(|part| {
                part.parse::<f64>()
                    .with_context(|| format!("line {}: not a number: {part}", line_no + 1))
            })
            .collect::<Result<_>>()?;
        if cols.len() < 2 {
            bail!(
                "line {}: expected at least one feature and a class",
                line_no + 1
            );
        }
        let time_idx = time_column(&names, cols.len());
        let class_idx = cols.len() - 1;
        if let Some(idx) = time_idx {
            if idx == class_idx {
                bail!("line {}: time column cannot be the class", line_no + 1);
            }
        }
        let mut row = Vec::new();
        for (i, &v) in cols.iter().enumerate() {
            if i == class_idx {
                continue;
            }
            if Some(i) == time_idx {
                continue;
            }
            row.push(v);
        }
        match n_features {
            None => n_features = Some(row.len()),
            Some(n) if n != row.len() => {
                bail!(
                    "line {}: expected {n} features, got {}",
                    line_no + 1,
                    row.len()
                )
            }
            Some(_) => {}
        }
        if let Some(idx) = time_idx {
            saw_time = true;
            times.push(cols[idx]);
        }
        features.extend(row);
        n_rows += 1;
    }
    if !in_data {
        bail!("missing @data section");
    }
    if n_rows == 0 {
        bail!("no data rows");
    }
    Ok(InitialArff {
        n_rows,
        n_features: n_features.unwrap(),
        features,
        times: if saw_time { Some(times) } else { None },
    })
}

fn attribute_name(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix("@attribute")
        .or_else(|| line.strip_prefix("@ATTRIBUTE"))
        .or_else(|| line.strip_prefix("@Attribute"))?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let name = if rest.starts_with('\'') || rest.starts_with('"') {
        let quote = rest.chars().next().unwrap();
        let body = &rest[1..];
        body.split(quote).next().unwrap_or("").to_string()
    } else {
        rest.split_whitespace().next().unwrap_or("").to_string()
    };
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn time_column(names: &[String], n_cols: usize) -> Option<usize> {
    if names.len() != n_cols {
        return None;
    }
    names.iter().position(|name| {
        let n = name.to_ascii_lowercase();
        n == "time" || n == "timestamp"
    })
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

    #[test]
    fn initial_arff_time_column_and_class() {
        let text = "\
@relation init
@attribute x numeric
@attribute timestamp numeric
@attribute y numeric
@attribute class {0,1}
@data
0,10,2,0
4,30,6,1
8,20,4,0
";
        let table = parse_initial_arff(text).unwrap();
        assert_eq!(table.n_rows, 3);
        assert_eq!(table.n_features, 2);
        assert_eq!(table.features, vec![0.0, 2.0, 4.0, 6.0, 8.0, 4.0]);
        assert_eq!(table.times.unwrap(), vec![10.0, 30.0, 20.0]);
    }

    #[test]
    fn initial_arff_without_time_has_no_timestamps() {
        let text = "@data\n1,2,0\n3,4,1\n";
        let table = parse_initial_arff(text).unwrap();
        assert_eq!(table.n_features, 2);
        assert!(table.times.is_none());
        assert_eq!(table.features, vec![1.0, 2.0, 3.0, 4.0]);
    }
}
