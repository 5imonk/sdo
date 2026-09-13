//! Semantic cluster labels from observer history (Algorithm 3.5) and L_ω updates.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use sdo::ObserverIndex;

#[derive(Debug, Clone, Default)]
struct ObserverClusterHist {
    /// Raw L_ω (label → weight), not yet normalized.
    observations: HashMap<i64, f64>,
    touched_at: f64,
}

/// Persistent cluster-observation history and last semantic label assignment.
#[derive(Debug, Clone, Default)]
pub(crate) struct ClusterLabelState {
    history: HashMap<ObserverIndex, ObserverClusterHist>,
    last_label: i64,
    cluster_of: HashMap<ObserverIndex, i64>,
    cluster_labels: Vec<i64>,
}

#[derive(Clone, Debug)]
struct QueueItem {
    score: f64,
    size: usize,
    min_obs: ObserverIndex,
    component_idx: usize,
}

impl PartialEq for QueueItem {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for QueueItem {}

impl PartialOrd for QueueItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for QueueItem {
    fn cmp(&self, other: &Self) -> Ordering {
        // Max-heap: higher score, then larger size, then smaller min_obs.
        self.score
            .partial_cmp(&other.score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.size.cmp(&other.size))
            .then_with(|| other.min_obs.cmp(&self.min_obs))
            .then_with(|| other.component_idx.cmp(&self.component_idx))
    }
}

impl ClusterLabelState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn cluster_of(&self, obs: ObserverIndex) -> Option<i64> {
        self.cluster_of.get(&obs).copied()
    }

    pub(crate) fn cluster_labels(&self) -> &[i64] {
        &self.cluster_labels
    }

    /// Hard observer label: argmax of raw historical L_ω (ties → smaller label).
    pub(crate) fn hard_label(&self, obs: ObserverIndex) -> Option<i64> {
        use crate::batch::UNASSIGNED_LABEL;
        let hist = self.history.get(&obs)?;
        let mut best_label = UNASSIGNED_LABEL;
        let mut best_w = f64::NEG_INFINITY;
        for (&lab, &w) in &hist.observations {
            if w > best_w || (w == best_w && lab < best_label) {
                best_w = w;
                best_label = lab;
            }
        }
        if best_w > 0.0 {
            Some(best_label)
        } else {
            None
        }
    }

    /// Point label from up to `x` active neighbors' hard labels (majority; ties → smaller label).
    pub(crate) fn prior_label_from_nearest(
        &self,
        nearest: &[(ObserverIndex, f64)],
        is_active: impl Fn(ObserverIndex) -> bool,
        x: usize,
        skip: Option<ObserverIndex>,
    ) -> i64 {
        use crate::batch::UNASSIGNED_LABEL;

        let mut votes: HashMap<i64, usize> = HashMap::new();
        let mut used = 0usize;
        for &(obs, _) in nearest {
            if skip == Some(obs) {
                continue;
            }
            if !is_active(obs) {
                continue;
            }
            if let Some(lab) = self.hard_label(obs) {
                *votes.entry(lab).or_insert(0) += 1;
            }
            used += 1;
            if used >= x {
                break;
            }
        }

        let mut best_label = UNASSIGNED_LABEL;
        let mut best_votes = 0usize;
        for (&label, &count) in &votes {
            if count > best_votes || (count == best_votes && label < best_label) {
                best_votes = count;
                best_label = label;
            }
        }
        if best_votes == 0 {
            UNASSIGNED_LABEL
        } else {
            best_label
        }
    }

    /// Normalized L_ω contributions for one observer (empty if no mass).
    pub(crate) fn normalized_distribution(&self, obs: ObserverIndex) -> Vec<(i64, f64)> {
        let Some(hist) = self.history.get(&obs) else {
            return Vec::new();
        };
        let total: f64 = hist.observations.values().sum();
        if total <= 0.0 {
            return Vec::new();
        }
        hist.observations
            .iter()
            .map(|(&c, &w)| (c, w / total))
            .collect()
    }

    /// Point label from up to `x` active neighbors in `nearest` (order preserved).
    ///
    /// `skip` excludes a sampled self-observer for that row.
    pub(crate) fn label_from_nearest(
        &self,
        nearest: &[(ObserverIndex, f64)],
        is_active: impl Fn(ObserverIndex) -> bool,
        x: usize,
        skip: Option<ObserverIndex>,
    ) -> i64 {
        use crate::batch::UNASSIGNED_LABEL;

        let mut scores: HashMap<i64, f64> = HashMap::new();
        let mut used = 0usize;
        for &(obs, _) in nearest {
            if skip == Some(obs) {
                continue;
            }
            if !is_active(obs) {
                continue;
            }
            for (c, w) in self.normalized_distribution(obs) {
                *scores.entry(c).or_insert(0.0) += w;
            }
            used += 1;
            if used >= x {
                break;
            }
        }

        let mut best_label = UNASSIGNED_LABEL;
        let mut best_score = f64::NEG_INFINITY;
        for (&label, &score) in &scores {
            if score > best_score || (score == best_score && label < best_label) {
                best_score = score;
                best_label = label;
            }
        }
        if best_score <= 0.0 {
            UNASSIGNED_LABEL
        } else {
            best_label
        }
    }

    /// Drop history for observers that are no longer in the stream.
    pub(crate) fn prune(&mut self, live: &HashSet<ObserverIndex>) {
        self.history.retain(|obs, _| live.contains(obs));
    }

    /// Assign semantic labels to DFS components, then each member observes with `batch_age`.
    pub(crate) fn assign_and_update(
        &mut self,
        components: &[Vec<ObserverIndex>],
        live: &HashSet<ObserverIndex>,
        fading: f64,
        batch_age: f64,
        now: f64,
    ) {
        self.prune(live);

        // Novel labels must not collide with any label already seen in history.
        for hist in self.history.values() {
            for &lab in hist.observations.keys() {
                self.last_label = self.last_label.max(lab);
            }
        }

        let n = components.len();
        let sums: Vec<HashMap<i64, f64>> = components
            .iter()
            .map(|s| component_label_sums(s, &self.history))
            .collect();

        let mut taken = HashSet::new();
        let mut assigned: Vec<Option<i64>> = vec![None; n];
        let mut heap = BinaryHeap::new();

        for (i, s) in components.iter().enumerate() {
            let (score, _) = best_available(&sums[i], &taken);
            let min_obs = s.iter().copied().min().unwrap_or(0);
            heap.push(QueueItem {
                score,
                size: s.len(),
                min_obs,
                component_idx: i,
            });
        }

        while let Some(item) = heap.pop() {
            let i = item.component_idx;
            if assigned[i].is_some() {
                continue;
            }
            let (score, cand) = best_available(&sums[i], &taken);
            if score <= 0.0 {
                self.last_label += 1;
                let label = self.last_label;
                assigned[i] = Some(label);
                taken.insert(label);
                continue;
            }
            if !taken.contains(&cand) {
                assigned[i] = Some(cand);
                taken.insert(cand);
            } else {
                let (score2, _) = best_available(&sums[i], &taken);
                let min_obs = components[i].iter().copied().min().unwrap_or(0);
                heap.push(QueueItem {
                    score: score2,
                    size: components[i].len(),
                    min_obs,
                    component_idx: i,
                });
            }
        }

        let mut cluster_of = HashMap::new();
        let mut cluster_labels = Vec::with_capacity(n);
        for (i, s) in components.iter().enumerate() {
            let label = assigned[i].expect("every component receives a label");
            cluster_labels.push(label);
            for &obs in s {
                cluster_of.insert(obs, label);
                self.observe(obs, label, fading, batch_age, now);
            }
        }
        self.cluster_of = cluster_of;
        self.cluster_labels = cluster_labels;
    }

    fn observe(&mut self, obs: ObserverIndex, label: i64, fading: f64, batch_age: f64, now: f64) {
        let hist = self
            .history
            .entry(obs)
            .or_insert_with(|| ObserverClusterHist {
                observations: HashMap::new(),
                touched_at: now,
            });
        let dt = now - hist.touched_at;
        if dt != 0.0 && fading != 1.0 {
            let factor = fading.powf(dt);
            for w in hist.observations.values_mut() {
                *w *= factor;
            }
        }
        *hist.observations.entry(label).or_insert(0.0) += batch_age;
        hist.touched_at = now;
    }

    #[cfg(test)]
    pub(crate) fn raw_observations(&self, obs: ObserverIndex) -> Option<&HashMap<i64, f64>> {
        self.history.get(&obs).map(|h| &h.observations)
    }

    #[cfg(test)]
    pub(crate) fn seed_history(&mut self, obs: ObserverIndex, label: i64, weight: f64, at: f64) {
        let hist = self
            .history
            .entry(obs)
            .or_insert_with(|| ObserverClusterHist {
                observations: HashMap::new(),
                touched_at: at,
            });
        hist.observations.insert(label, weight);
        hist.touched_at = at;
    }
}

/// Σ_ω l_ωc over observers in the component (normalized per observer).
fn component_label_sums(
    component: &[ObserverIndex],
    history: &HashMap<ObserverIndex, ObserverClusterHist>,
) -> HashMap<i64, f64> {
    let mut sums = HashMap::new();
    for &obs in component {
        let Some(hist) = history.get(&obs) else {
            continue;
        };
        let total: f64 = hist.observations.values().sum();
        if total <= 0.0 {
            continue;
        }
        for (&c, &w) in &hist.observations {
            *sums.entry(c).or_insert(0.0) += w / total;
        }
    }
    sums
}

/// Best available label and its score; `(0, 0)` when none have positive mass.
fn best_available(sums: &HashMap<i64, f64>, taken: &HashSet<i64>) -> (f64, i64) {
    let mut best_score = f64::NEG_INFINITY;
    let mut best_label = 0i64;
    let mut found = false;
    for (&label, &sum) in sums {
        if taken.contains(&label) {
            continue;
        }
        if !found || sum > best_score || (sum == best_score && label < best_label) {
            best_score = sum;
            best_label = label;
            found = true;
        }
    }
    if !found || best_score <= 0.0 {
        (0.0, 0)
    } else {
        (best_score, best_label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_label_is_argmax_of_history() {
        let mut state = ClusterLabelState::new();
        state.seed_history(0, 1, 5.0, 0.0);
        state.seed_history(0, 2, 10.0, 0.0);
        assert_eq!(state.hard_label(0), Some(2));
        state.seed_history(1, 3, 1.0, 0.0);
        state.seed_history(1, 4, 1.0, 0.0);
        // Tie → smaller label
        assert_eq!(state.hard_label(1), Some(3));
    }

    #[test]
    fn prior_label_majority_of_hard_labels() {
        let mut state = ClusterLabelState::new();
        state.seed_history(0, 1, 1.0, 0.0);
        state.seed_history(1, 1, 1.0, 0.0);
        state.seed_history(2, 2, 1.0, 0.0);
        let nearest = vec![(0, 0.1), (1, 0.2), (2, 0.3)];
        let prior = state.prior_label_from_nearest(&nearest, |_| true, 3, None);
        assert_eq!(prior, 1);
    }

    #[test]
    fn empty_history_assigns_novel_labels() {
        let mut state = ClusterLabelState::new();
        let components = vec![vec![0usize, 1], vec![2usize]];
        let live: HashSet<_> = [0, 1, 2].into_iter().collect();
        state.assign_and_update(&components, &live, 0.9, 1.0, 0.0);
        assert_eq!(state.cluster_labels(), &[1, 2]);
        assert_eq!(state.cluster_of(0), Some(1));
        assert_eq!(state.cluster_of(2), Some(2));
    }

    #[test]
    fn larger_split_inherits_majority_label() {
        let mut state = ClusterLabelState::new();
        // Three observers strongly affiliated with label 1; one with nothing.
        state.seed_history(0, 1, 10.0, 0.0);
        state.seed_history(1, 1, 10.0, 0.0);
        state.seed_history(2, 1, 10.0, 0.0);
        let components = vec![vec![0usize, 1, 2], vec![3usize]];
        let live: HashSet<_> = [0, 1, 2, 3].into_iter().collect();
        state.assign_and_update(&components, &live, 1.0, 1.0, 1.0);
        assert_eq!(state.cluster_of(0), Some(1));
        assert_eq!(state.cluster_of(1), Some(1));
        assert_eq!(state.cluster_of(2), Some(1));
        assert_eq!(state.cluster_of(3), Some(2)); // novel
    }

    #[test]
    fn conflict_gives_label_to_higher_score_then_recalculates() {
        let mut state = ClusterLabelState::new();
        state.seed_history(0, 1, 5.0, 0.0);
        state.seed_history(1, 1, 5.0, 0.0);
        state.seed_history(2, 1, 1.0, 0.0);
        // Also give small component a second label for recalculation.
        state.seed_history(2, 3, 0.5, 0.0);
        let components = vec![vec![0usize, 1], vec![2usize]];
        let live: HashSet<_> = [0, 1, 2].into_iter().collect();
        state.assign_and_update(&components, &live, 1.0, 1.0, 1.0);
        assert_eq!(state.cluster_of(0), Some(1));
        // Component {2} wanted 1 (higher mass than 3) but taken → gets 3.
        assert_eq!(state.cluster_of(2), Some(3));
    }

    #[test]
    fn observe_adds_batch_age_and_fades() {
        let mut state = ClusterLabelState::new();
        let components = vec![vec![0usize]];
        let live: HashSet<_> = [0].into_iter().collect();
        state.assign_and_update(&components, &live, 0.5, 2.0, 0.0);
        let w0 = state.raw_observations(0).unwrap()[&1];
        assert!((w0 - 2.0).abs() < 1e-12);

        // Δt=1, f=0.5 → old weight *= 0.5, then += 3.
        state.assign_and_update(&components, &live, 0.5, 3.0, 1.0);
        let w1 = state.raw_observations(0).unwrap()[&1];
        assert!((w1 - (2.0 * 0.5 + 3.0)).abs() < 1e-12);
    }
}
