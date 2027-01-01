// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rayon::prelude::*;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

static NAN_ORDER_WARNED: AtomicBool = AtomicBool::new(false);

fn cmp_f64(a: f64, b: f64) -> Ordering {
    if a.is_nan() || b.is_nan() {
        if !NAN_ORDER_WARNED.swap(true, AtomicOrdering::Relaxed) {
            eprintln!(
                "eval: NaN in a metric ordering; using total_cmp. This indicates a logic error upstream"
            );
        }
    }
    a.total_cmp(&b)
}

/// Clustering scores against ground truth. `n_eval` is the number of points used
/// after dropping noise (`true_label == -1`).
#[derive(Debug, Clone, Copy)]
pub struct ClusterScores {
    pub n_eval: usize,
    pub ari: f64,
    pub nmi: f64,
    pub purity: f64,
    /// 1 − H(true|pred) / H(true). `1` when the true labels carry no entropy.
    pub homogeneity: f64,
    /// 1 − H(pred|true) / H(pred). `1` when the predicted labels carry no entropy.
    pub completeness: f64,
    /// Harmonic mean of homogeneity and completeness.
    pub v_measure: f64,
    /// Macro-F1 after mapping each predicted cluster to its majority true class.
    pub macro_f1: f64,
    /// Chance-adjusted mutual information (arithmetic normalisation, sklearn AMI).
    pub ami: f64,
    /// Point-level CMM. `NaN` until filled; noise and age are not in the contingency.
    pub cmm: f64,
    /// Temporal Silhouette of the predicted labels. `NaN` until filled.
    pub ts: f64,
    pub n_pred_clusters: usize,
    pub n_true_clusters: usize,
}

impl ClusterScores {
    pub fn empty(n_eval: usize, n_pred_clusters: usize, n_true_clusters: usize) -> Self {
        Self {
            n_eval,
            ari: f64::NAN,
            nmi: f64::NAN,
            purity: f64::NAN,
            homogeneity: f64::NAN,
            completeness: f64::NAN,
            v_measure: f64::NAN,
            macro_f1: f64::NAN,
            ami: f64::NAN,
            cmm: f64::NAN,
            ts: f64::NAN,
            n_pred_clusters,
            n_true_clusters,
        }
    }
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
        return ClusterScores::empty(0, n_pred_clusters, n_true_clusters);
    }
    let true_labs: Vec<i64> = pairs.iter().map(|(t, _)| *t).collect();
    let pred_labs: Vec<i64> = pairs.iter().map(|(_, p)| *p).collect();
    let (table, row, col) = contingency(&true_labs, &pred_labs);
    let n = n_eval as f64;
    let h_true = entropy(&row, n);
    let h_pred = entropy(&col, n);
    let mi = mutual_info(&table, &row, &col, n);
    let homogeneity = one_minus_ratio(conditional_entropy(&table, &col, n, true), h_true);
    let completeness = one_minus_ratio(conditional_entropy(&table, &row, n, false), h_pred);
    ClusterScores {
        n_eval,
        ari: adjusted_rand_from(&table, &row, &col, n_eval),
        nmi: normalized_mi(mi, h_true, h_pred),
        purity: purity_from(&table, n_eval),
        homogeneity,
        completeness,
        v_measure: harmonic(homogeneity, completeness),
        macro_f1: macro_f1_from(&table, &row, &col),
        ami: adjusted_mi(mi, h_true, h_pred, &row, &col, n_eval),
        cmm: f64::NAN,
        ts: f64::NAN,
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

fn contingency(
    y_true: &[i64],
    y_pred: &[i64],
) -> (
    HashMap<(i64, i64), usize>,
    HashMap<i64, usize>,
    HashMap<i64, usize>,
) {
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
    adjusted_rand_from(&table, &row, &col, n)
}

fn adjusted_rand_from(
    table: &HashMap<(i64, i64), usize>,
    row: &HashMap<i64, usize>,
    col: &HashMap<i64, usize>,
    n: usize,
) -> f64 {
    if n < 2 {
        return 1.0;
    }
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
    let mi = mutual_info(&table, &row, &col, n);
    normalized_mi(mi, entropy(&row, n), entropy(&col, n))
}

fn mutual_info(
    table: &HashMap<(i64, i64), usize>,
    row: &HashMap<i64, usize>,
    col: &HashMap<i64, usize>,
    n: f64,
) -> f64 {
    let mut mi = 0.0;
    for (&(t, p), &nij) in table {
        if nij == 0 {
            continue;
        }
        let ni = *row.get(&t).unwrap() as f64;
        let nj = *col.get(&p).unwrap() as f64;
        let nij = nij as f64;
        mi += (nij / n) * (n * nij / (ni * nj)).ln();
    }
    mi
}

fn normalized_mi(mi: f64, h_true: f64, h_pred: f64) -> f64 {
    let denom = 0.5 * (h_true + h_pred);
    if denom.abs() < 1e-15 {
        1.0
    } else {
        mi / denom
    }
}

/// H(true|pred) when `on_pred`, otherwise H(pred|true).
fn conditional_entropy(
    table: &HashMap<(i64, i64), usize>,
    given: &HashMap<i64, usize>,
    n: f64,
    on_pred: bool,
) -> f64 {
    let mut h = 0.0;
    for (&(t, p), &nij) in table {
        if nij == 0 {
            continue;
        }
        let key = if on_pred { p } else { t };
        let n_given = *given.get(&key).unwrap() as f64;
        let nij = nij as f64;
        h -= (nij / n) * (nij / n_given).ln();
    }
    h
}

fn one_minus_ratio(conditional: f64, marginal: f64) -> f64 {
    if marginal.abs() < 1e-15 {
        1.0
    } else {
        1.0 - conditional / marginal
    }
}

fn harmonic(a: f64, b: f64) -> f64 {
    if a + b <= 0.0 {
        0.0
    } else {
        2.0 * a * b / (a + b)
    }
}

fn adjusted_mi(
    mi: f64,
    h_true: f64,
    h_pred: f64,
    row: &HashMap<i64, usize>,
    col: &HashMap<i64, usize>,
    n: usize,
) -> f64 {
    let emi = expected_mutual_info(row, col, n);
    let denom = 0.5 * (h_true + h_pred) - emi;
    if denom.abs() < 1e-15 {
        1.0
    } else {
        (mi - emi) / denom
    }
}

/// sklearn `expected_mutual_information` via the hypergeometric sum.
fn expected_mutual_info(row: &HashMap<i64, usize>, col: &HashMap<i64, usize>, n: usize) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let mut log_fact = vec![0.0; n + 1];
    for i in 1..=n {
        log_fact[i] = log_fact[i - 1] + (i as f64).ln();
    }
    let ln = |k: usize| log_fact[k];
    let mut emi = 0.0;
    let n_f = n as f64;
    for &ai in row.values() {
        for &bj in col.values() {
            if ai == 0 || bj == 0 {
                continue;
            }
            let start = (ai + bj).saturating_sub(n);
            let end = ai.min(bj);
            for nij in start..=end {
                if nij == 0 {
                    continue;
                }
                let log_p = ln(ai) - ln(nij) - ln(ai - nij) + ln(n - ai)
                    - ln(bj - nij)
                    - ln(n - ai - (bj - nij))
                    - (ln(n) - ln(bj) - ln(n - bj));
                let p = log_p.exp();
                if !p.is_finite() || p == 0.0 {
                    continue;
                }
                let nij_f = nij as f64;
                emi += p * (nij_f / n_f) * (n_f * nij_f / (ai as f64 * bj as f64)).ln();
            }
        }
    }
    emi
}

fn macro_f1_from(
    table: &HashMap<(i64, i64), usize>,
    row: &HashMap<i64, usize>,
    col: &HashMap<i64, usize>,
) -> f64 {
    if row.is_empty() {
        return f64::NAN;
    }
    let mut best: HashMap<i64, (i64, usize)> = HashMap::new();
    for (&(t, p), &nij) in table {
        let slot = best.entry(p).or_insert((t, 0));
        if nij > slot.1 || (nij == slot.1 && t < slot.0) {
            *slot = (t, nij);
        }
    }
    let mut tp: HashMap<i64, f64> = HashMap::new();
    let mut mass: HashMap<i64, f64> = HashMap::new();
    for (p, (t, _)) in &best {
        let size = *col.get(p).unwrap_or(&0) as f64;
        *mass.entry(*t).or_insert(0.0) += size;
        let hit = *table.get(&(*t, *p)).unwrap_or(&0) as f64;
        *tp.entry(*t).or_insert(0.0) += hit;
    }
    let mut sum = 0.0;
    for (class, &support) in row {
        let support = support as f64;
        let tp = tp.get(class).copied().unwrap_or(0.0);
        let mass = mass.get(class).copied().unwrap_or(0.0);
        let precision = if mass == 0.0 { 0.0 } else { tp / mass };
        let recall = if support == 0.0 { 0.0 } else { tp / support };
        let f1 = if precision + recall == 0.0 {
            0.0
        } else {
            2.0 * precision * recall / (precision + recall)
        };
        sum += f1;
    }
    sum / row.len() as f64
}

fn purity_from(table: &HashMap<(i64, i64), usize>, n: usize) -> f64 {
    if n == 0 {
        return f64::NAN;
    }
    let mut by_cluster: HashMap<i64, usize> = HashMap::new();
    for (&(_t, p), &nij) in table {
        let slot = by_cluster.entry(p).or_insert(0);
        if nij > *slot {
            *slot = nij;
        }
    }
    by_cluster.values().sum::<usize>() as f64 / n as f64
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
        *by_cluster.entry(p).or_default().entry(t).or_insert(0) += 1;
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
    /// Precision among the `k` highest scores, `k` = number of finite noise labels.
    pub precision_at_k: f64,
    /// Highest true-positive rate among cutoffs whose false-positive rate is ≤ `fpr`.
    pub tpr_at_fpr: f64,
}

impl OutlierDetection {
    pub fn nan() -> Self {
        Self {
            roc_auc: f64::NAN,
            average_precision: f64::NAN,
            precision_at_k: f64::NAN,
            tpr_at_fpr: f64::NAN,
        }
    }
}

/// ROC AUC (Mann–Whitney, ties count half), non-interpolated average precision,
/// precision at the true outlier count, and TPR at a fixed FPR.
/// Non-finite scores are dropped. Higher score means more outlier-like.
pub fn outlier_detection(y_true: &[i64], relative: &[f64], fpr: f64) -> OutlierDetection {
    assert_eq!(y_true.len(), relative.len());
    let mut pairs: Vec<(f64, bool)> = y_true
        .iter()
        .zip(relative)
        .filter_map(|(&label, &score)| score.is_finite().then_some((score, label == -1)))
        .collect();
    let n_pos = pairs.iter().filter(|(_, noise)| *noise).count();
    let n_neg = pairs.len() - n_pos;
    if n_pos == 0 || n_neg == 0 {
        return OutlierDetection::nan();
    }
    pairs.sort_by(|a, b| cmp_f64(b.0, a.0));
    let precision_at_k = {
        let hits = pairs.iter().take(n_pos).filter(|(_, noise)| *noise).count();
        hits as f64 / n_pos as f64
    };
    let fpr_cap = fpr.clamp(0.0, 1.0);
    let mut tpr_at_fpr = 0.0;
    let mut seen_pos = 0.0;
    let mut seen_neg = 0.0;
    let mut i = 0;
    while i < pairs.len() {
        let score = pairs[i].0;
        let start = i;
        while i < pairs.len() && pairs[i].0 == score {
            if pairs[i].1 {
                seen_pos += 1.0;
            } else {
                seen_neg += 1.0;
            }
            i += 1;
        }
        let fpr_now = seen_neg / n_neg as f64;
        if fpr_now <= fpr_cap {
            tpr_at_fpr = seen_pos / n_pos as f64;
        }
        let _ = start;
    }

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
        precision_at_k,
        tpr_at_fpr,
    }
}

/// Same window as [`scores_after`].
pub fn outlier_detection_after(
    y_true: &[i64],
    relative: &[f64],
    offset: usize,
    fpr: f64,
) -> OutlierDetection {
    let start = offset.min(y_true.len()).min(relative.len());
    outlier_detection(&y_true[start..], &relative[start..], fpr)
}

/// Point-level CMM. Weight of a point `age` steps before the end is `2^(-age/horizon)`.
/// `horizon == 0` gives every point weight 1. Noise (`−1`) and `unassigned` predictions
/// are never correct. Each predicted cluster maps to the inlier class with the largest weight.
pub fn point_cmm(y_true: &[i64], y_pred: &[i64], horizon: usize, unassigned: i64) -> f64 {
    assert_eq!(y_true.len(), y_pred.len());
    let n = y_true.len();
    if n == 0 {
        return f64::NAN;
    }
    let weight = |index: usize| -> f64 {
        if horizon == 0 {
            1.0
        } else {
            let age = (n - 1 - index) as f64;
            2f64.powf(-age / horizon as f64)
        }
    };
    let mut class_in_cluster: HashMap<(i64, i64), f64> = HashMap::new();
    let mut total = 0.0;
    let mut inlier = 0.0;
    for (i, (&t, &p)) in y_true.iter().zip(y_pred).enumerate() {
        let w = weight(i);
        total += w;
        if t != -1 {
            inlier += w;
            if p != unassigned {
                *class_in_cluster.entry((p, t)).or_insert(0.0) += w;
            }
        }
    }
    if total == 0.0 || inlier == 0.0 {
        return f64::NAN;
    }
    let mut mapped: HashMap<i64, i64> = HashMap::new();
    let mut best_w: HashMap<i64, f64> = HashMap::new();
    for ((p, t), w) in class_in_cluster {
        let slot = best_w.entry(p).or_insert(f64::NEG_INFINITY);
        if w > *slot || ((w - *slot).abs() <= 1e-15 && t < *mapped.get(&p).unwrap_or(&i64::MAX)) {
            *slot = w;
            mapped.insert(p, t);
        }
    }
    let mut correct = 0.0;
    for (i, (&t, &p)) in y_true.iter().zip(y_pred).enumerate() {
        if t == -1 || p == unassigned {
            continue;
        }
        if mapped.get(&p) == Some(&t) {
            correct += weight(i);
        }
    }
    (correct / total).clamp(0.0, 1.0)
}

/// One tumbling block, `end` is the exclusive index in the evaluated slice.
#[derive(Debug, Clone, Copy)]
pub struct HorizonBlock {
    pub end: usize,
    pub scores: ClusterScores,
    pub outlier: OutlierDetection,
}

/// Mean of the block scores. Empty input is all `NaN`.
#[derive(Debug, Clone, Copy)]
pub struct HorizonMeans {
    pub ari: f64,
    pub nmi: f64,
    pub purity: f64,
    pub homogeneity: f64,
    pub completeness: f64,
    pub v_measure: f64,
    pub macro_f1: f64,
    pub ami: f64,
    pub cmm: f64,
    pub roc_auc: f64,
    pub average_precision: f64,
    pub precision_at_k: f64,
    pub tpr_at_fpr: f64,
}

impl HorizonMeans {
    pub fn nan() -> Self {
        Self {
            ari: f64::NAN,
            nmi: f64::NAN,
            purity: f64::NAN,
            homogeneity: f64::NAN,
            completeness: f64::NAN,
            v_measure: f64::NAN,
            macro_f1: f64::NAN,
            ami: f64::NAN,
            cmm: f64::NAN,
            roc_auc: f64::NAN,
            average_precision: f64::NAN,
            precision_at_k: f64::NAN,
            tpr_at_fpr: f64::NAN,
        }
    }

    pub fn from_blocks(blocks: &[HorizonBlock]) -> Self {
        if blocks.is_empty() {
            return Self::nan();
        }
        Self {
            ari: mean_of(blocks.iter().map(|b| b.scores.ari)),
            nmi: mean_of(blocks.iter().map(|b| b.scores.nmi)),
            purity: mean_of(blocks.iter().map(|b| b.scores.purity)),
            homogeneity: mean_of(blocks.iter().map(|b| b.scores.homogeneity)),
            completeness: mean_of(blocks.iter().map(|b| b.scores.completeness)),
            v_measure: mean_of(blocks.iter().map(|b| b.scores.v_measure)),
            macro_f1: mean_of(blocks.iter().map(|b| b.scores.macro_f1)),
            ami: mean_of(blocks.iter().map(|b| b.scores.ami)),
            cmm: mean_of(blocks.iter().map(|b| b.scores.cmm)),
            roc_auc: mean_of(blocks.iter().map(|b| b.outlier.roc_auc)),
            average_precision: mean_of(blocks.iter().map(|b| b.outlier.average_precision)),
            precision_at_k: mean_of(blocks.iter().map(|b| b.outlier.precision_at_k)),
            tpr_at_fpr: mean_of(blocks.iter().map(|b| b.outlier.tpr_at_fpr)),
        }
    }
}

fn mean_of(xs: impl Iterator<Item = f64>) -> f64 {
    let mut sum = 0.0;
    let mut n = 0.0;
    for v in xs {
        if v.is_finite() {
            sum += v;
            n += 1.0;
        }
    }
    if n == 0.0 {
        f64::NAN
    } else {
        sum / n
    }
}

/// Tumbling blocks of `block` points. `block == 0` is one block over the whole slice.
/// A trailing remainder is kept when it has at least two points, or when it is the only block.
pub fn horizon_blocks(
    y_true: &[i64],
    y_pred: &[i64],
    relative: &[f64],
    block: usize,
    cmm_horizon: usize,
    unassigned: i64,
    fpr: f64,
) -> Vec<HorizonBlock> {
    assert_eq!(y_true.len(), y_pred.len());
    assert_eq!(y_true.len(), relative.len());
    let n = y_true.len();
    if n == 0 {
        return Vec::new();
    }
    let width = if block == 0 { n } else { block.max(1) };
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    while start < n {
        let end = (start + width).min(n);
        let rest = end - start;
        let last = end == n;
        if !last || rest >= 2 || ranges.is_empty() {
            ranges.push((start, end));
        }
        start = end;
    }
    ranges
        .into_iter()
        .map(|(start, end)| {
            let mut scores = scores(&y_true[start..end], &y_pred[start..end]);
            scores.cmm = point_cmm(
                &y_true[start..end],
                &y_pred[start..end],
                cmm_horizon,
                unassigned,
            );
            let outlier = outlier_detection(&y_true[start..end], &relative[start..end], fpr);
            HorizonBlock {
                end,
                scores,
                outlier,
            }
        })
        .collect()
}

/// Scores on `y[offset..]`. The model may already have seen the prefix.
/// An offset at or past the end yields an empty eval (non-finite metrics).
pub fn scores_after(y_true: &[i64], y_pred: &[i64], offset: usize) -> ClusterScores {
    let start = offset.min(y_true.len());
    scores(&y_true[start..], &y_pred[start..])
}

/// Inclusive range of the last `window` points of the scored suffix.
/// `score-offset` is applied first. `window = 0` turns the window off.
pub fn window_bounds(n: usize, score_offset: usize, window: usize) -> Option<(usize, usize)> {
    if window == 0 || n == 0 {
        return None;
    }
    let suffix_start = score_offset.min(n);
    let suffix_len = n.saturating_sub(suffix_start);
    if suffix_len == 0 {
        return None;
    }
    let take = window.min(suffix_len);
    Some((n - take, n))
}

/// Scores of the last `window` points of the scored suffix.
pub fn window_scores(
    y_true: &[i64],
    y_pred: &[i64],
    window: usize,
    score_offset: usize,
) -> Option<ClusterScores> {
    let n = y_true.len().min(y_pred.len());
    let (start, end) = window_bounds(n, score_offset, window)?;
    Some(scores(&y_true[start..end], &y_pred[start..end]))
}

/// Outlier scores of the same window on the scored suffix.
pub fn window_outlier(
    y_true: &[i64],
    ranking: &[f64],
    window: usize,
    score_offset: usize,
    fpr: f64,
) -> Option<OutlierDetection> {
    let n = y_true.len().min(ranking.len());
    let (start, end) = window_bounds(n, score_offset, window)?;
    Some(outlier_detection(&y_true[start..end], &ranking[start..end], fpr))
}

/// Parameters of the Temporal Silhouette (Iglesias Vázquez et al., 2023).
#[derive(Debug, Clone, Copy)]
pub struct TsParams {
    /// Centered moving-average width of the temporal centroid.
    pub window: usize,
    /// Other-cluster neighbors used for the temporal inter-distance.
    pub neighbors: usize,
    /// Weight of the inter-arrival penalty.
    pub sigma: f64,
}

/// Internal Temporal Silhouette of predicted labels. Unassigned points are dropped.
/// `features` is row-major and aligned with `times` and `labels`.
/// `NaN` when no assigned point remains.
pub fn temporal_silhouette(
    features: &[f64],
    n_features: usize,
    times: &[f64],
    labels: &[i64],
    unassigned: i64,
    params: TsParams,
) -> f64 {
    let n = labels.len();
    if n == 0 || n_features == 0 || times.len() != n || features.len() != n * n_features {
        return f64::NAN;
    }
    let keep: Vec<usize> = (0..n).filter(|&i| labels[i] != unassigned).collect();
    if keep.is_empty() {
        return f64::NAN;
    }
    let mut order: Vec<usize> = keep.clone();
    order.sort_by(|&a, &b| cmp_f64(times[a], times[b]).then(a.cmp(&b)));

    let mut pos_of = vec![0usize; n];
    for (pos, &idx) in order.iter().enumerate() {
        pos_of[idx] = pos;
    }

    let mut cluster_ids: Vec<i64> = Vec::new();
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    for &idx in &order {
        let label = labels[idx];
        if let Some(slot) = cluster_ids.iter().position(|&id| id == label) {
            clusters[slot].push(idx);
        } else {
            cluster_ids.push(label);
            clusters.push(vec![idx]);
        }
    }

    let mut weighted = 0.0;
    let mut total = 0.0;
    for members in &clusters {
        let card = members.len() as f64;
        let ts_a = cluster_ts(
            features, n_features, times, labels, members, &order, &pos_of, params,
        );
        weighted += sgn(ts_a) * ts_a * ts_a * card;
        total += card;
    }
    if total == 0.0 {
        return f64::NAN;
    }
    let ts2 = weighted / total;
    sgn(ts2) * ts2.abs().sqrt()
}

fn cluster_ts(
    features: &[f64],
    n_features: usize,
    times: &[f64],
    labels: &[i64],
    members: &[usize],
    order: &[usize],
    pos_of: &[usize],
    params: TsParams,
) -> f64 {
    if members.len() < 2 {
        return 0.0;
    }
    let centroids = moving_centroids(features, n_features, members, params.window.max(1));
    let gamma = inter_arrival_penalty(times, members);
    let delta = centroid_jump_penalty(n_features, &centroids);
    let factor = (1.0 - delta) / (1.0 + params.sigma * gamma);
    let neighbors = params.neighbors.max(1);
    let parts: Vec<f64> = members
        .par_iter()
        .enumerate()
        .map(|(local, &idx)| {
            let alpha = dist(features, n_features, idx, &centroids[local * n_features..]);
            let ratio = match nearest_other_mean(
                features,
                n_features,
                times,
                labels,
                idx,
                labels[idx],
                order,
                pos_of[idx],
                neighbors,
            ) {
                Some(beta) => {
                    let denom = alpha.max(beta);
                    if denom > 0.0 {
                        (beta - alpha) / denom
                    } else {
                        0.0
                    }
                }
                None => 0.0,
            };
            (1.0 + ratio) * factor - 1.0
        })
        .collect();
    let sum: f64 = parts.iter().sum();
    sum / members.len() as f64
}

fn moving_centroids(
    features: &[f64],
    n_features: usize,
    members: &[usize],
    window: usize,
) -> Vec<f64> {
    let n = members.len();
    let mut out = vec![0.0; n * n_features];
    let left = (window - 1) / 2;
    let right = window / 2;
    for i in 0..n {
        let start = i.saturating_sub(left);
        let end = (i + right + 1).min(n);
        let count = (end - start) as f64;
        for j in start..end {
            let src = members[j] * n_features;
            let dst = i * n_features;
            for d in 0..n_features {
                out[dst + d] += features[src + d];
            }
        }
        let dst = i * n_features;
        for d in 0..n_features {
            out[dst + d] /= count;
        }
    }
    out
}

fn inter_arrival_penalty(times: &[f64], members: &[usize]) -> f64 {
    if members.len() < 2 {
        return 0.0;
    }
    let gaps: Vec<f64> = members
        .windows(2)
        .map(|w| times[w[1]] - times[w[0]])
        .collect();
    outlier_fraction(&gaps, true) / members.len() as f64
}

fn centroid_jump_penalty(n_features: usize, centroids: &[f64]) -> f64 {
    let n = centroids.len() / n_features;
    if n < 2 {
        return 0.0;
    }
    let mut jumps = Vec::with_capacity(n - 1);
    for i in 1..n {
        jumps.push(dist_slices(
            &centroids[(i - 1) * n_features..i * n_features],
            &centroids[i * n_features..(i + 1) * n_features],
        ));
    }
    let denom = jumps.len() as f64;
    if denom == 0.0 {
        0.0
    } else {
        outlier_fraction(&jumps, false) / denom
    }
}

/// Count of points farther than `3` scaled MADs from the median, over `xs.len()`.
/// Integer gaps use a scale floor of 1, matching the reference implementation.
fn outlier_fraction(xs: &[f64], integer_scale: bool) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let med = median(xs);
    let abs_dev: Vec<f64> = xs.iter().map(|v| (v - med).abs()).collect();
    let mad = median(&abs_dev) * 1.482602218505602;
    let scale = if integer_scale {
        if mad < 1.0 {
            1.0
        } else {
            mad
        }
    } else if mad == 0.0 {
        1.0
    } else {
        mad
    };
    xs.iter().filter(|v| (*v - med).abs() / scale > 3.0).count() as f64
}

fn median(xs: &[f64]) -> f64 {
    let mut finite: Vec<f64> = xs.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return 0.0;
    }
    finite.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = finite.len();
    if n % 2 == 1 {
        finite[n / 2]
    } else {
        (finite[n / 2 - 1] + finite[n / 2]) / 2.0
    }
}

fn nearest_other_mean(
    features: &[f64],
    n_features: usize,
    times: &[f64],
    labels: &[i64],
    idx: usize,
    own: i64,
    order: &[usize],
    pos: usize,
    neighbors: usize,
) -> Option<f64> {
    let mut left = pos;
    let mut right = pos + 1;
    let mut picked = Vec::with_capacity(neighbors);
    while picked.len() < neighbors && (left > 0 || right < order.len()) {
        let take_left = if left == 0 {
            false
        } else if right >= order.len() {
            true
        } else {
            let dl = (times[order[left - 1]] - times[idx]).abs();
            let dr = (times[order[right]] - times[idx]).abs();
            dl <= dr
        };
        let candidate = if take_left {
            left -= 1;
            order[left]
        } else {
            let at = order[right];
            right += 1;
            at
        };
        if labels[candidate] != own {
            picked.push(candidate);
        }
    }
    if picked.is_empty() {
        return None;
    }
    let mut best = f64::INFINITY;
    let mut seen = HashMap::<i64, (f64, usize)>::new();
    for other in picked {
        let label = labels[other];
        let slot = seen.entry(label).or_insert((0.0, 0));
        slot.0 += dist_points(features, n_features, idx, other);
        slot.1 += 1;
    }
    for (sum, count) in seen.values() {
        best = best.min(sum / *count as f64);
    }
    best.is_finite().then_some(best)
}

fn dist(features: &[f64], n_features: usize, idx: usize, centroid: &[f64]) -> f64 {
    dist_slices(
        &features[idx * n_features..(idx + 1) * n_features],
        centroid,
    )
}

fn dist_points(features: &[f64], n_features: usize, a: usize, b: usize) -> f64 {
    dist_slices(
        &features[a * n_features..(a + 1) * n_features],
        &features[b * n_features..(b + 1) * n_features],
    )
}

fn dist_slices(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            let d = x - y;
            d * d
        })
        .sum::<f64>()
        .sqrt()
}

fn sgn(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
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
    fn window_uses_the_scored_suffix() {
        let y_true = [0, 0, 1, 1, 0];
        let y_pred = [0, 1, 1, 1, 0];
        let (start, end) = window_bounds(5, 2, 2).unwrap();
        assert_eq!((start, end), (3, 5));
        let win = window_scores(&y_true, &y_pred, 2, 2).unwrap();
        assert_eq!(win.n_eval, 2);
        assert!(window_scores(&y_true, &y_pred, 0, 0).is_none());
        let outlier = window_outlier(&[-1, 0, -1, 0, -1], &[0.9, 0.1, 0.8, 0.2, 0.7], 2, 1, 0.01)
            .unwrap();
        assert!(outlier.roc_auc.is_finite());
    }

    #[test]
    fn outlier_detection_ranks_noise_and_skips_non_finite_scores() {
        let y_true = [-1, 0, -1, 1, 0];
        let perfect = [0.9, 0.2, 0.8, 0.1, f64::NAN];
        let hit = outlier_detection(&y_true, &perfect, 0.01);
        assert!((hit.roc_auc - 1.0).abs() < 1e-12);
        assert!((hit.average_precision - 1.0).abs() < 1e-12);
        assert!((hit.precision_at_k - 1.0).abs() < 1e-12);
        assert!((hit.tpr_at_fpr - 1.0).abs() < 1e-12);

        let inverted = [0.1, 0.9, 0.2, 0.8, 0.7];
        let miss = outlier_detection(&y_true, &inverted, 0.5);
        assert!(miss.roc_auc < 0.5);
        assert!(miss.average_precision < hit.average_precision);
        assert!(miss.precision_at_k < 1.0);
        assert!((miss.tpr_at_fpr - 0.0).abs() < 1e-12);

        let ties = outlier_detection(&[-1, 0], &[0.4, 0.4], 0.01);
        assert!((ties.roc_auc - 0.5).abs() < 1e-12);

        let no_noise = outlier_detection(&[0, 1], &[0.2, 0.9], 0.01);
        assert!(!no_noise.roc_auc.is_finite());
        assert!(!no_noise.average_precision.is_finite());
        assert!(!no_noise.precision_at_k.is_finite());

        let offset = outlier_detection_after(&y_true, &perfect, 2, 0.01);
        assert!((offset.roc_auc - 1.0).abs() < 1e-12);
    }

    #[test]
    fn partition_scores_reward_a_perfect_split_and_penalise_one_cluster() {
        let perfect_t = [0, 0, 1, 1];
        let perfect_p = [0, 0, 1, 1];
        let hit = scores(&perfect_t, &perfect_p);
        assert!((hit.homogeneity - 1.0).abs() < 1e-12);
        assert!((hit.completeness - 1.0).abs() < 1e-12);
        assert!((hit.v_measure - 1.0).abs() < 1e-12);
        assert!((hit.macro_f1 - 1.0).abs() < 1e-12);
        assert!((hit.ami - 1.0).abs() < 1e-9);

        let merged = scores(&perfect_t, &[0, 0, 0, 0]);
        assert!(merged.homogeneity.abs() < 1e-12);
        assert!((merged.completeness - 1.0).abs() < 1e-12);
        assert!(merged.v_measure.abs() < 1e-12);
        assert!((merged.macro_f1 - (1.0 / 3.0)).abs() < 1e-12);

        let crossed = scores(&perfect_t, &[0, 1, 0, 1]);
        assert!(crossed.ami < 0.0);
    }

    #[test]
    fn point_cmm_favours_the_recent_mapping_under_a_short_horizon() {
        let y_true = [0, 0, 1, 1];
        let y_pred = [0, 0, 0, 1];
        let faded = point_cmm(&y_true, &y_pred, 1, i64::MIN);
        assert!((faded - 0.8).abs() < 1e-9, "faded {faded}");
        let flat = point_cmm(&y_true, &y_pred, 0, i64::MIN);
        assert!((flat - 0.75).abs() < 1e-12);
        assert!(faded > flat);
        assert!((point_cmm(&y_true, &y_true, 4, i64::MIN) - 1.0).abs() < 1e-12);
        let noise = point_cmm(&[-1, 0], &[5, 5], 0, i64::MIN);
        assert!((noise - 0.5).abs() < 1e-12);
        let dropped = point_cmm(&[0], &[i64::MIN], 0, i64::MIN);
        assert!((dropped - 0.0).abs() < 1e-12);
    }

    #[test]
    fn horizon_mean_matches_the_full_stream_when_the_block_covers_it() {
        let y_true = [0, 0, 1, 1];
        let y_pred = [0, 0, 1, 1];
        let relative = [0.1, 0.2, 0.3, 0.9];
        let blocks = horizon_blocks(&y_true, &y_pred, &relative, 1000, 1000, i64::MIN, 0.01);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].end, 4);
        let means = HorizonMeans::from_blocks(&blocks);
        let full = scores(&y_true, &y_pred);
        assert!((means.ari - full.ari).abs() < 1e-12);
        assert!((means.v_measure - full.v_measure).abs() < 1e-12);
        let two = horizon_blocks(&y_true, &y_pred, &relative, 2, 1000, i64::MIN, 0.01);
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].end, 2);
        assert_eq!(two[1].end, 4);
    }

    #[test]
    fn temporal_silhouette_prefers_separated_blocks() {
        let params = TsParams {
            window: 4,
            neighbors: 4,
            sigma: 1.0,
        };
        let mut features = Vec::new();
        let mut times = Vec::new();
        for i in 0..20 {
            let x = if i < 10 { 0.0 } else { 10.0 };
            features.push(x);
            times.push(i as f64);
        }
        let separated: Vec<i64> = (0..20).map(|i| if i < 10 { 0 } else { 1 }).collect();
        let mixed: Vec<i64> = (0..20).map(|i| i % 2).collect();
        let good = temporal_silhouette(&features, 1, &times, &separated, -1, params);
        let bad = temporal_silhouette(&features, 1, &times, &mixed, -1, params);
        assert!(good > bad, "separated {good} should beat mixed {bad}");
        assert!(good.is_finite() && bad.is_finite());

        let mut with_gap = separated.clone();
        with_gap[3] = -1;
        let dropped = temporal_silhouette(&features, 1, &times, &with_gap, -1, params);
        assert!(dropped.is_finite());
    }
}
