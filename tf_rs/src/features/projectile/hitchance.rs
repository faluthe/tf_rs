//! How likely a shot is to land where the target really ends up.
//!
//! Predictions get worse the further ahead they look and the faster the target moves. The error a
//! shot's prediction is likely to have is modelled from how far off logged shots were, as a
//! spread around the predicted spot, and the chance is how much of that spread falls within reach.

/// Typical error in units of a shot taking a second against a target at `TYPICAL_SPEED`, and how
/// steeply it grows with flight time. Fitted to logged shots against bots, to be refitted.
const ERROR_AT_SECOND: f32 = 150.0;
const ERROR_GROWTH: f32 = 1.2;
const TYPICAL_SPEED: f32 = 250.0;
/// Even standing targets start moving, and slow ones are part way there
const STILL_SHARE: f32 = 0.3;

/// Middle error of a shot's prediction `flight` seconds ahead, against a target going `speed`
fn median_error(flight: f32, speed: f32) -> f32 {
    let speed_scale = STILL_SHARE + (1.0 - STILL_SHARE) * (speed / TYPICAL_SPEED).min(1.5);
    ERROR_AT_SECOND * flight.max(0.0).powf(ERROR_GROWTH) * speed_scale
}

/// Chance a shot `flight` seconds ahead of a target going `speed` lands within `radius` of them
pub(super) fn chance(flight: f32, speed: f32, radius: f32) -> f32 {
    // Errors spread around the predicted spot in every direction, the distance from it follows a
    // Rayleigh distribution whose median is sigma * sqrt(2 ln 2)
    let sigma = median_error(flight, speed) / (2.0 * std::f32::consts::LN_2).sqrt();
    if sigma <= 0.0 {
        return 1.0;
    }
    1.0 - (-(radius * radius) / (2.0 * sigma * sigma)).exp()
}
