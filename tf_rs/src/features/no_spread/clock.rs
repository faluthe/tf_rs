//! The server's clock. Bullets are seeded with the time their command is run at on it, so to know
//! them ahead we need to know what it'll say.
//!
//! `playerperf` prints when the server last ran one of our commands. We ask for it now and then,
//! and what it says minus when we asked is how far ahead the server's clock is, the trip there
//! included. That's all it takes as commands make the same trip.

use std::collections::VecDeque;

/// Differences averaged, each is off by whatever the network and the server's frame were
const SAMPLES: usize = 5;
/// Seconds between requests, and until there are enough differences to average
const INTERVAL: f64 = 5.0;
const FIRST_INTERVAL: f64 = 0.5;
/// Seconds a reply is waited for
const TIMEOUT: f64 = 2.0;

/// Milliseconds a seed has to last before it can be guessed over a network
const MIN_STEP: f64 = 1.0;

#[derive(Default)]
pub struct Clock {
    /// How far ahead of ours the server's clock was, oldest first
    offsets: VecDeque<f64>,
    /// Newest time the server gave
    server_time: f64,
    /// When the request being waited on was sent
    asked: Option<f64>,
    next_ask: f64,
    /// The second half of a reply is still to come
    expects_commands: bool,
}

impl Clock {
    pub const fn new() -> Clock {
        Clock {
            offsets: VecDeque::new(),
            server_time: 0.0,
            asked: None,
            next_ask: 0.0,
            expects_commands: false,
        }
    }

    /// Whether to ask the server for its time now, which the caller then does
    pub fn ask(&mut self, now: f64) -> bool {
        if self.asked.is_some_and(|asked| now - asked < TIMEOUT) || now < self.next_ask {
            return false;
        }
        self.asked = Some(now);
        self.expects_commands = false;
        self.next_ask = now
            + if self.offsets.len() < SAMPLES {
                FIRST_INTERVAL
            } else {
                INTERVAL
            };
        true
    }

    /// Take in text the server printed to our console, `tick` seconds being a tick. Returns
    /// whether it was a reply to us.
    pub fn reply(&mut self, text: &str, tick: f64) -> bool {
        match Line::parse(text) {
            Some(Line::Ran(server_time)) => {
                let Some(asked) = self.asked.take() else {
                    return false;
                };
                self.expects_commands = true;
                if server_time > self.server_time {
                    self.server_time = server_time;
                    // The last command it ran was a tick before it got to the request
                    self.offsets.push_back(server_time - asked + tick);
                    if self.offsets.len() > SAMPLES {
                        self.offsets.pop_front();
                    }
                }
                true
            }
            Some(Line::Commands) => std::mem::take(&mut self.expects_commands),
            None => false,
        }
    }

    /// What the server's clock will say when it runs a command sent `now`, none until it's known
    pub fn server_time(&self, now: f64) -> Option<f64> {
        let count = self.offsets.len();
        (count > 0).then(|| now + self.offsets.iter().sum::<f64>() / count as f64)
    }
}

/// A line of playerperf's reply, which is one of each when asked for a single record
enum Line {
    /// Time commands were last run at
    Ran(f64),
    /// How many commands came in the last packet
    Commands,
}

impl Line {
    fn parse(text: &str) -> Option<Line> {
        let line = text.strip_suffix('\n').unwrap_or(text);
        let words: Vec<&str> = line.split(' ').collect();
        let float = |s: &str| s.contains('.').then(|| s.parse::<f64>().ok()).flatten();
        let int = |s: &str| s.parse::<i32>().ok();
        match words[..] {
            [time, commands, corrected, simulated, game, "vel", speed] => {
                int(commands)?;
                int(corrected)?;
                float(simulated)?;
                float(game)?;
                float(speed)?;
                Some(Line::Ran(float(time)?))
            }
            [time, commands, dropped] => {
                float(time)?;
                int(commands)?;
                int(dropped)?;
                Some(Line::Commands)
            }
            _ => None,
        }
    }
}

/// The time in milliseconds as the server rounds it to seed bullets
fn rounded(server_time: f64) -> f32 {
    (server_time * 1000.0) as f32
}

/// Seed of the bullets fired by a command run at `server_time`
pub fn seed(server_time: f64) -> i32 {
    rounded(server_time).to_bits() as i32
}

/// Milliseconds a seed lasts at `server_time`. The longer the server's been up, the coarser its
/// clock gets when rounded.
pub fn step(server_time: f64) -> f64 {
    let time = rounded(server_time);
    time.next_up() as f64 - time as f64
}

/// Whether seeds last long enough at `server_time` to be guessed over a network
pub fn guessable(server_time: f64) -> bool {
    step(server_time) >= MIN_STEP
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f64 = 0.015;

    #[test]
    fn seeds_are_the_bits_of_the_rounded_time() {
        assert_eq!(seed(1.0), 0x447A_0000);
        // 10000000.4 ms, a whole number is the closest there is
        assert_eq!(seed(10000.0004), 10_000_000f32.to_bits() as i32);
        assert_eq!(seed(10000.0011), seed(10000.0009));
        assert_eq!(seed(10000.001) - seed(10000.0), 1);
    }

    #[test]
    fn steps_grow_with_uptime() {
        let hours = |h: f64| step(h * 3600.0);
        assert_eq!(hours(2.0), 0.5);
        assert_eq!(hours(2.4), 1.0);
        assert_eq!(hours(18.7), 8.0);
        assert_eq!(hours(37.5), 16.0);
        assert!(!guessable(2.0 * 3600.0));
        assert!(guessable(2.4 * 3600.0));
    }

    #[test]
    fn replies_set_the_offset() {
        let mut clock = Clock::new();
        assert!(clock.ask(100.0));
        assert!(!clock.ask(100.1));
        assert_eq!(clock.server_time(101.0), None);
        assert!(clock.reply("5100.035 1 0 66.015 66.015 vel 0.00\n", TICK));
        assert!(clock.reply("5100.035 1 0\n", TICK));
        let time = clock.server_time(101.0).unwrap();
        assert!((time - 5101.05).abs() < 1e-6, "{time}");
    }

    #[test]
    fn differences_are_averaged() {
        let mut clock = Clock::new();
        for i in 0..20 {
            let now = i as f64 * 10.0;
            assert!(clock.ask(now));
            // The first ones are way off and should be gone by the end
            let off = match i {
                0..10 => 3.0,
                _ if i % 2 == 0 => 0.01,
                _ => -0.01,
            };
            let text = format!("{:.3} 1 0 1.000 1.000 vel 1.00\n", 1000.0 + now + off);
            assert!(clock.reply(&text, 0.0));
        }
        let offset = clock.server_time(0.0).unwrap() - 1000.0;
        assert!(offset.abs() < 0.0021, "{offset}");
    }

    #[test]
    fn only_replies_to_us_are_taken() {
        let mut clock = Clock::new();
        let ran = "5100.035 1 0 66.015 66.015 vel 0.00\n";
        assert!(!clock.reply(ran, TICK));
        assert!(!clock.reply("5100.035 1 0\n", TICK));
        assert!(clock.ask(0.0));
        // More than one record, someone typed it into the console
        assert!(!clock.reply(&format!("{ran}{ran}"), TICK));
        assert!(!clock.reply("#game_player_joined_game", TICK));
        assert!(!clock.reply("1 2 3", TICK));
        assert!(clock.reply(ran, TICK));
        assert!(!clock.reply(ran, TICK));
        assert!(clock.reply("5100.035 1 0\n", TICK));
        assert!(!clock.reply("5100.035 1 0\n", TICK));
    }

    #[test]
    fn asks_again_without_a_reply() {
        let mut clock = Clock::new();
        assert!(clock.ask(10.0));
        assert!(!clock.ask(11.9));
        assert!(clock.ask(12.0));
    }
}
