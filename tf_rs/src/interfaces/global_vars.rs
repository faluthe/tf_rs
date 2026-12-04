#[derive(Clone, Copy)]
pub struct GlobalVars {
    pub realtime: f32,
    _framecount: i32,
    _absoluteframetime: f32,
    pub curtime: f32,
    pub frametime: f32,
    _maxclients: i32,
    pub tickcount: i32,
    pub interval_per_tick: f32,
    _interpolation_amount: f32,
    _sim_ticks_this_frame: i32,
    _network_protocol: i32,
}

/// Nearest tick to `time`, with ticks `interval` seconds apart
pub fn time_to_ticks(time: f32, interval: f32) -> i32 {
    (0.5 + time / interval) as i32
}

impl GlobalVars {
    /// Nearest tick to `time`
    pub fn time_to_ticks(&self, time: f32) -> i32 {
        time_to_ticks(time, self.interval_per_tick)
    }

    pub fn ticks_to_time(&self, ticks: i32) -> f32 {
        self.interval_per_tick * ticks as f32
    }
}
