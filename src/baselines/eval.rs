use crate::baselines::StreamCluster;

/// Predict the current model, then learn the point. One label per row.
pub fn prequential(model: &mut dyn StreamCluster, features: &[f64], width: usize) -> Vec<i64> {
    let mut labels = Vec::with_capacity(features.len() / width.max(1));
    for row in features.chunks_exact(width) {
        let label = model.predict_one(row);
        model.learn_one(row);
        labels.push(label);
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arff::{load_arff, scale_features_unit_box};
    use crate::baselines::DbStream;
    use crate::metrics::scores_after;

    fn score_arff(
        model: &mut dyn StreamCluster,
        path: &std::path::Path,
        score_offset: usize,
    ) -> anyhow::Result<crate::metrics::ClusterScores> {
        let mut table = load_arff(path)?;
        scale_features_unit_box(&mut table);
        let predicted = prequential(model, &table.features, table.n_features);
        Ok(scores_after(&table.labels, &predicted, score_offset))
    }

    #[test]
    fn tiny_arff_yields_finite_scores() {
        let path = std::env::temp_dir().join("sdo-eval-baseline-tiny.arff");
        std::fs::write(
            &path,
            "@relation t\n@attribute x numeric\n@attribute y numeric\n@attribute c numeric\n@data\n0,0,0\n0.1,0,0\n0,0.1,0\n5,5,1\n5.1,5,1\n5,5.2,1\n",
        )
        .unwrap();
        let mut model = DbStream::new(0.4, 0.01, 100, 0.3, 0.0);
        let scores = score_arff(&mut model, &path, 0).unwrap();
        assert!(scores.n_eval > 0);
        assert!(scores.ari.is_finite());
        assert!(scores.nmi.is_finite());
        assert!(scores.purity.is_finite());
    }
}
