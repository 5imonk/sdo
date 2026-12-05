use std::collections::HashMap;

/// Clustering scores against ground truth. `n_eval` is the number of points used
/// after dropping noise (`true_label == -1`).
#[derive(Debug, Clone, Copy)]
pub struct ClusterScores {
    pub n_eval: usize,
    pub ari: f64,
    pub nmi: f64,
    pub purity: f64,
    pub n_pred_clusters: usize,
    pub n_true_clusters: usize,
}

pub fn scores(y_true: &[i64], y_pred: &[i64]) -> ClusterScores {
    assert_eq!(y_true.len(), y_pred.len());
    let pairs: Vec<(i64, i64)> = y_true
        .iter()
        .zip(y_pred)
        .filter(|(t, _)| **t != -1)
        .map(|(t, p)| (*t, *p))
        .collect();
    let n_eval = pairs.len();
    let n_pred_clusters = unique_count(pairs.iter().map(|(_, p)| *p));
    let n_true_clusters = unique_count(pairs.iter().map(|(t, _)| *t));
    if n_eval == 0 {
        return ClusterScores {
            n_eval: 0,
            ari: f64::NAN,
            nmi: f64::NAN,
            purity: f64::NAN,
            n_pred_clusters,
            n_true_clusters,
        };
    }
    let true_labs: Vec<i64> = pairs.iter().map(|(t, _)| *t).collect();
    let pred_labs: Vec<i64> = pairs.iter().map(|(_, p)| *p).collect();
    ClusterScores {
        n_eval,
        ari: adjusted_rand_index(&true_labs, &pred_labs),
        nmi: normalized_mutual_info(&true_labs, &pred_labs),
        purity: purity(&true_labs, &pred_labs),
        n_pred_clusters,
        n_true_clusters,
    }
}

fn unique_count(iter: impl Iterator<Item = i64>) -> usize {
    let mut seen = HashMap::<i64, ()>::new();
    for v in iter {
        seen.insert(v, ());
    }
    seen.len()
}

fn comb2(n: usize) -> f64 {
    if n < 2 {
        0.0
    } else {
        (n as f64) * ((n - 1) as f64) / 2.0
    }
}

fn contingency(y_true: &[i64], y_pred: &[i64]) -> (HashMap<(i64, i64), usize>, HashMap<i64, usize>, HashMap<i64, usize>) {
    let mut table = HashMap::<(i64, i64), usize>::new();
    let mut row = HashMap::<i64, usize>::new();
    let mut col = HashMap::<i64, usize>::new();
    for (&t, &p) in y_true.iter().zip(y_pred) {
        *table.entry((t, p)).or_insert(0) += 1;
        *row.entry(t).or_insert(0) += 1;
        *col.entry(p).or_insert(0) += 1;
    }
    (table, row, col)
}

/// sklearn `adjusted_rand_score`
pub fn adjusted_rand_index(y_true: &[i64], y_pred: &[i64]) -> f64 {
    let n = y_true.len();
    if n < 2 {
        return 1.0;
    }
    let (table, row, col) = contingency(y_true, y_pred);
    let sum_comb = table.values().map(|&c| comb2(c)).sum::<f64>();
    let sum_comb_c = row.values().map(|&c| comb2(c)).sum::<f64>();
    let sum_comb_k = col.values().map(|&c| comb2(c)).sum::<f64>();
    let n_comb = comb2(n);
    if n_comb == 0.0 {
        return 1.0;
    }
    let expected = sum_comb_c * sum_comb_k / n_comb;
    let max_index = 0.5 * (sum_comb_c + sum_comb_k);
    let denom = max_index - expected;
    if denom.abs() < 1e-15 {
        return 1.0;
    }
    (sum_comb - expected) / denom
}

/// sklearn `normalized_mutual_info_score` with arithmetic average
pub fn normalized_mutual_info(y_true: &[i64], y_pred: &[i64]) -> f64 {
    let n = y_true.len() as f64;
    if n == 0.0 {
        return f64::NAN;
    }
    let (table, row, col) = contingency(y_true, y_pred);
    let mut mi = 0.0;
    for (&(t, p), &nij) in &table {
        if nij == 0 {
            continue;
        }
        let ni = *row.get(&t).unwrap() as f64;
        let nj = *col.get(&p).unwrap() as f64;
        let nij = nij as f64;
        mi += (nij / n) * (n * nij / (ni * nj)).ln();
    }
    let h_true = entropy(&row, n);
    let h_pred = entropy(&col, n);
    let denom = 0.5 * (h_true + h_pred);
    if denom.abs() < 1e-15 {
        1.0
    } else {
        mi / denom
    }
}

fn entropy(counts: &HashMap<i64, usize>, n: f64) -> f64 {
    let mut h = 0.0;
    for &c in counts.values() {
        if c == 0 {
            continue;
        }
        let p = c as f64 / n;
        h -= p * p.ln();
    }
    h
}

pub fn purity(y_true: &[i64], y_pred: &[i64]) -> f64 {
    let n = y_true.len();
    if n == 0 {
        return f64::NAN;
    }
    let mut by_cluster: HashMap<i64, HashMap<i64, usize>> = HashMap::new();
    for (&t, &p) in y_true.iter().zip(y_pred) {
        *by_cluster
            .entry(p)
            .or_default()
            .entry(t)
            .or_insert(0) += 1;
    }
    let majority: usize = by_cluster
        .values()
        .map(|inner| inner.values().copied().max().unwrap_or(0))
        .sum();
    majority as f64 / n as f64
}

/// Ranking of the relative outlier score against noise (`true_label == -1`).
/// Both are `NaN` when every finite score is noise or every finite score is an inlier.
#[derive(Debug, Clone, Copy)]
pub struct OutlierDetection {
    pub roc_auc: f64,
    pub average_precision: f64,
}

/// ROC AUC (Mann–Whitney, ties count half) and non-interpolated average precision.
/// Non-finite scores are dropped. Higher score means more outlier-like.
pub fn outlier_detection(y_true: &[i64], relative: &[f64]) -> OutlierDetection {
    assert_eq!(y_true.len(), relative.len());
    let mut pairs: Vec<(f64, bool)> = y_true
        .iter()
        .zip(relative)
        .filter_map(|(&label, &score)| score.is_finite().then_some((score, label == -1)))
        .collect();
    let n_pos = pairs.iter().filter(|(_, noise)| *noise).count();
    let n_neg = pairs.len() - n_pos;
    if n_pos == 0 || n_neg == 0 {
        return OutlierDetection {
            roc_auc: f64::NAN,
            average_precision: f64::NAN,
        };
    }
    pairs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut tp = 0.0;
    let mut ap = 0.0;
    for (rank, (_, noise)) in pairs.iter().enumerate() {
        if *noise {
            tp += 1.0;
            ap += tp / (rank + 1) as f64;
        }
    }

    let mut above = 0.0;
    let mut auc = 0.0;
    let mut i = 0;
    while i < pairs.len() {
        let score = pairs[i].0;
        let start = i;
        while i < pairs.len() && pairs[i].0 == score {
            i += 1;
        }
        let group_pos = pairs[start..i].iter().filter(|(_, noise)| *noise).count() as f64;
        let group_neg = (i - start) as f64 - group_pos;
        auc += group_neg * (above + group_pos / 2.0);
        above += group_pos;
    }
    OutlierDetection {
        roc_auc: auc / (n_pos as f64 * n_neg as f64),
        average_precision: ap / n_pos as f64,
    }
}

/// Same window as [`scores_after`].
pub fn outlier_detection_after(y_true: &[i64], relative: &[f64], offset: usize) -> OutlierDetection {
    let start = offset.min(y_true.len()).min(relative.len());
    outlier_detection(&y_true[start..], &relative[start..])
}

/// Scores on `y[offset..]`. The model may already have seen the prefix.
/// An offset at or past the end yields an empty eval (non-finite metrics).
pub fn scores_after(y_true: &[i64], y_pred: &[i64], offset: usize) -> ClusterScores {
    let start = offset.min(y_true.len());
    scores(&y_true[start..], &y_pred[start..])
}

/// Rolling window of the last `window` points (or all if shorter), noise-filtered.
pub fn window_scores(y_true: &[i64], y_pred: &[i64], window: usize) -> Option<ClusterScores> {
    if window == 0 || y_true.is_empty() {
        return None;
    }
    let start = y_true.len().saturating_sub(window);
    Some(scores(&y_true[start..], &y_pred[start..]))
}

/// Unique predicted labels in `[0, i]` sampled along the stream.
pub fn unique_pred_over_time(y_pred: &[i64], max_points: usize) -> Vec<(usize, usize)> {
    if y_pred.is_empty() {
        return Vec::new();
    }
    let step = (y_pred.len() / max_points.max(1)).max(1);
    let mut seen = HashMap::<i64, ()>::new();
    let mut out = Vec::new();
    for (i, &lab) in y_pred.iter().enumerate() {
        seen.insert(lab, ());
        if i % step == 0 || i + 1 == y_pred.len() {
            out.push((i + 1, seen.len()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_after_drops_prefix_and_rejects_past_the_end() {
        let y_true = [0, 0, 1, 1];
        let y_pred = [0, 1, 1, 1];
        let full = scores(&y_true, &y_pred);
        let tail = scores_after(&y_true, &y_pred, 2);
        assert_eq!(tail.n_eval, 2);
        assert!(tail.ari > full.ari);
        assert!((tail.ari - 1.0).abs() < 1e-9);
        let same = scores_after(&y_true, &y_pred, 0);
        assert_eq!(same.n_eval, full.n_eval);
        assert!((same.ari - full.ari).abs() < 1e-12);
        let empty = scores_after(&y_true, &y_pred, 4);
        assert_eq!(empty.n_eval, 0);
        assert!(!empty.ari.is_finite());
    }

    #[test]
    fn outlier_detection_ranks_noise_and_skips_non_finite_scores() {
        let y_true = [-1, 0, -1, 1, 0];
        let perfect = [0.9, 0.2, 0.8, 0.1, f64::NAN];
        let hit = outlier_detection(&y_true, &perfect);
        assert!((hit.roc_auc - 1.0).abs() < 1e-12);
        assert!((hit.average_precision - 1.0).abs() < 1e-12);

        let inverted = [0.1, 0.9, 0.2, 0.8, 0.7];
        let miss = outlier_detection(&y_true, &inverted);
        assert!(miss.roc_auc < 0.5);
        assert!(miss.average_precision < hit.average_precision);

        let ties = outlier_detection(&[-1, 0], &[0.4, 0.4]);
        assert!((ties.roc_auc - 0.5).abs() < 1e-12);

        let no_noise = outlier_detection(&[0, 1], &[0.2, 0.9]);
        assert!(!no_noise.roc_auc.is_finite());
        assert!(!no_noise.average_precision.is_finite());

        let offset = outlier_detection_after(&y_true, &perfect, 2);
        assert!((offset.roc_auc - 1.0).abs() < 1e-12);
    }
}
