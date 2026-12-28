/// Estimate only the remaining volume. A large opening print counts once in
/// actual volume; its implied rate gets little weight until progress is material.
#[no_mangle]
pub extern "C" fn volume_total(actual: f64, baseline: f64, progress: f64) -> f64 {
    if !actual.is_finite() || actual < 0.0 || !baseline.is_finite() || baseline <= 0.0
        || !(0.0..1.0).contains(&progress)
    {
        return f64::NAN;
    }
    let pace = (actual / baseline / progress.max(0.01)).clamp(0.0, 3.0);
    let weight = progress * progress;
    actual + baseline * (1.0 - progress) * (1.0 + weight * (pace - 1.0))
}

#[cfg(test)]
mod tests {
    use super::volume_total;
    #[test]
    fn opening_print_does_not_set_the_remaining_rate() {
        let total = volume_total(5000.0, 1000.0, 0.01);
        assert!((5980.0..6000.0).contains(&total));
        assert_eq!(volume_total(500.0, 1000.0, 0.5), 1000.0);
        assert!(volume_total(5000.0, 1000.0, 0.999) < 5004.0);
        assert!(volume_total(5000.0, 1000.0, 1.0).is_nan());
    }
}
