/// Linear-interpolation quantile (NumPy `method="linear"` default).
#[allow(dead_code)]
pub fn quantile_linear(sorted: &[usize], rho: f64) -> f64 {
    assert!(!sorted.is_empty());
    if sorted.len() == 1 {
        return sorted[0] as f64;
    }
    let pos = (sorted.len() - 1) as f64 * rho;
    let lower = pos.floor() as usize;
    let upper = pos.ceil() as usize;
    if lower == upper {
        return sorted[lower] as f64;
    }
    let weight = pos - lower as f64;
    sorted[lower] as f64 * (1.0 - weight) + sorted[upper] as f64 * weight
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantile_matches_numpy_style() {
        let mut v = vec![1usize, 3, 5, 7, 9];
        v.sort_unstable();
        let q = quantile_linear(&v, 0.3);
        assert!((q - 3.4).abs() < 1e-9);
    }
}
