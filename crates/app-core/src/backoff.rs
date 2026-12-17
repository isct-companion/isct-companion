//! Capped exponential retry in the caller's chosen unit. Attempt zero is
//! the first retry. Services own their initial interval, multiplier and cap.
pub(crate) fn delay(first: i64, factor: i64, maximum: i64, attempt: u32) -> i64 {
    first
        .saturating_mul(factor.saturating_pow(attempt))
        .min(maximum)
}
