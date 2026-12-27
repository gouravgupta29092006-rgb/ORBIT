use rust_decimal::{Decimal as D, MathematicalOps};

pub fn mean(values: &[D]) -> Option<D> {
    if values.is_empty() {
        return None;
    }
    let sum = values.iter().try_fold(D::ZERO, |a, v| a.checked_add(*v))?;
    sum.checked_div(D::from(values.len() as u64))
}
pub fn deviation(values: &[D]) -> Option<D> {
    let m = mean(values)?;
    let squares: Option<Vec<_>> = values
        .iter()
        .map(|v| {
            let d = v.checked_sub(m)?;
            d.checked_mul(d)
        })
        .collect();
    mean(&squares?)?.sqrt()
}
pub fn median(values: &[D]) -> Option<D> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort();
    let n = sorted.len();
    if n % 2 == 1 {
        Some(sorted[n / 2])
    } else {
        sorted[n / 2 - 1]
            .checked_add(sorted[n / 2])?
            .checked_div(D::from(2))
    }
}
pub fn zscore(values: &[D]) -> Option<D> {
    let m = mean(values)?;
    let sd = deviation(values)?;
    values.last()?.checked_sub(m)?.checked_div(sd)
}
pub fn mad_zscore(values: &[D]) -> Option<D> {
    let m = median(values)?;
    let deviations: Option<Vec<_>> = values
        .iter()
        .map(|v| v.checked_sub(m).map(|d| d.abs()))
        .collect();
    let mad = median(&deviations?)?;
    values
        .last()?
        .checked_sub(m)?
        .checked_mul(D::new(67448975, 8))?
        .checked_div(mad)
}
pub fn returns(values: &[D]) -> Vec<Option<D>> {
    let mut out = vec![None; values.len()];
    for i in 1..values.len() {
        out[i] = values[i]
            .checked_sub(values[i - 1])
            .and_then(|v| v.checked_div(values[i - 1]));
    }
    out
}
// Root mean square of simple returns, exponentially weighted after an SMA seed.
pub fn ewma_volatility(values: &[D], period: usize) -> Vec<Option<D>> {
    let r = returns(values);
    let squared: Vec<_> = r
        .into_iter()
        .map(|v| v.and_then(|x| x.checked_mul(x)))
        .collect();
    let alpha = D::from(2) / D::from((period + 1) as u64);
    super::indicators::smooth(&squared, period, alpha)
        .into_iter()
        .map(|v| v.and_then(|x| x.sqrt()))
        .collect()
}
