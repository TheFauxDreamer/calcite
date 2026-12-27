use calcite_parity::{compare_lines, double_bits, run_java};

/// `calcite_math` matches HotSpot on x86-64. HotSpot on other processors rounds more sines and cosines differently.
const TRIG_ALLOWED_PER_MILLION: usize = if cfg!(target_arch = "x86_64") { 1_500 } else { 100_000 };

fn matches_vanilla(name: &str, function: fn(f64) -> f64, allowed_per_million: usize) {
    let vanilla = run_java(
        env!("CARGO_MANIFEST_DIR"),
        "tests/MathParity.java",
        &["2000000", name],
        &[],
    );
    let ours: Vec<String> = vanilla
        .iter()
        .map(|line| {
            let (label, _) = line.split_once('=').expect("line has a value");
            let input = label
                .rsplit(' ')
                .next()
                .expect("label ends with the input")
                .parse::<i64>()
                .unwrap_or_else(|error| panic!("{line:?} has no input bits: {error}"));
            format!("{label}={}", double_bits(function(f64::from_bits(input as u64))))
        })
        .collect();
    let comparison = compare_lines(&vanilla, &ours);
    println!(
        "{name}: {} of {} results differ from HotSpot in the last bits",
        comparison.inexact, comparison.approximate
    );
    assert!(
        comparison.inexact * 1_000_000 <= comparison.approximate * allowed_per_million,
        "too many results differ from HotSpot"
    );
}

#[test]
fn log_matches_vanilla() {
    matches_vanilla("log", calcite_math::log, 100);
}

#[test]
fn sin_matches_vanilla() {
    matches_vanilla("sin", calcite_math::sin, TRIG_ALLOWED_PER_MILLION);
}

#[test]
fn cos_matches_vanilla() {
    matches_vanilla("cos", calcite_math::cos, TRIG_ALLOWED_PER_MILLION);
}

#[test]
fn pow_of_e_matches_vanilla() {
    matches_vanilla("pow_e", |x| calcite_math::pow(std::f64::consts::E, x), 1_000);
}

#[test]
fn pow_matches_vanilla() {
    matches_vanilla("pow43", |x| calcite_math::pow(x, 1.333_333_333_333_333_3), 1_000);
    matches_vanilla("pow23", |x| calcite_math::pow(x, 0.666_666_666_666_666_6), 1_000);
}

#[test]
fn asin_matches_strict_math() {
    matches_vanilla("asin", calcite_math::asin, 0);
}

#[test]
fn acos_matches_strict_math() {
    matches_vanilla("acos", calcite_math::acos, 0);
}

#[test]
fn log1p_matches_strict_math() {
    matches_vanilla("log1p", calcite_math::log1p, 0);
}

#[test]
fn atan2_matches_strict_math() {
    let vanilla = run_java(env!("CARGO_MANIFEST_DIR"), "tests/MathParity.java", &["2000000", "atan2"], &[]);
    let ours: Vec<String> = vanilla
        .iter()
        .map(|line| {
            let (label, _) = line.split_once('=').expect("line has a value");
            let mut inputs = label.split(' ').skip(1).map(|bits| f64::from_bits(bits.parse::<i64>().expect("input is bits") as u64));
            let (y, x) = (inputs.next().expect("label has y"), inputs.next().expect("label has x"));
            format!("{label}={}", double_bits(calcite_math::atan2(y, x)))
        })
        .collect();
    compare_lines(&vanilla, &ours);
}
