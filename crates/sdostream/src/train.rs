use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::score::stream_score_tree;

/// Core SDOstream step (dSalmon `fitPredict_impl`). Returns `(score, sampled_observer)`.
pub fn fit_predict_impl(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_index: i64,
    last_added_index: i64,
    last_added_time: f64,
) -> (f64, bool) {
    let x = config.x();
    let k = config.k();
    let sampling_prefactor = config.sampling_prefactor();

    if model.is_empty() {
        let _id = model
            .insert(point.to_vec(), now)
            .expect("first insert cannot duplicate key");
        return (0.0, true);
    }

    let observations_sum = model.observations_sum(now);
    let nearest_pairs = model.knn(point, x);
    let worst = model
        .worst_index(now)
        .expect("non-empty model has worst observer");
    let score = if fit_only {
        0.0
    } else {
        stream_score_tree(model, point)
    };

    let observations_nearest_sum = model.update_nearest(&nearest_pairs, now);
    let observations_sum = observations_sum + nearest_pairs.len() as f64;

    let u: f64 = rng.gen();
    let add_as_observer = (u * observations_sum * (last_index - last_added_index) as f64)
        < (sampling_prefactor * observations_nearest_sum * (now - last_added_time));

    let sampled = if add_as_observer {
        if model.len() < k {
            model
                .insert(point.to_vec(), now)
                .expect("insert under capacity");
        } else {
            model
                .replace(worst, point.to_vec(), now)
                .expect("replace with new coords");
        }
        true
    } else {
        false
    };

    (score, sampled)
}
