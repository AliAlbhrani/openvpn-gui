use std::time::Instant;

use crate::vpn::types::RawStats;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rates {
    pub down_bps: u64,
    pub up_bps: u64,
}

#[derive(Default)]
pub struct RateMeter {
    last: Option<(RawStats, Instant)>,
}

impl RateMeter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, s: RawStats, at: Instant) -> Rates {
        let rates = match self.last {
            Some((prev, t0)) => {
                let ms = at.saturating_duration_since(t0).as_millis() as u64;
                let per_sec = |now: u64, before: u64| match ms {
                    0 => 0,
                    _ => now.saturating_sub(before) * 1000 / ms,
                };
                Rates {
                    down_bps: per_sec(s.bytes_in, prev.bytes_in),
                    up_bps: per_sec(s.bytes_out, prev.bytes_out),
                }
            }
            None => Rates::default(),
        };
        self.last = Some((s, at));
        rates
    }
}

pub fn fmt_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if n < 1000 {
        return format!("{n} B");
    }
    let mut v = n as f64 / 1000.0;
    let mut unit = 0;
    while v >= 1000.0 && unit < UNITS.len() - 1 {
        v /= 1000.0;
        unit += 1;
    }
    if v < 10.0 {
        format!("{v:.1} {}", UNITS[unit])
    } else {
        format!("{v:.0} {}", UNITS[unit])
    }
}

pub fn fmt_rate(bps: u64) -> String {
    format!("{}/s", fmt_bytes(bps))
}

pub fn fmt_duration(secs: u64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test] fn duration() { assert_eq!(fmt_duration(761), "00:12:41"); assert_eq!(fmt_duration(90061), "25:01:01"); }
    #[test] fn bytes() { assert_eq!(fmt_bytes(999), "999 B"); assert_eq!(fmt_bytes(1_200_000), "1.2 MB"); assert_eq!(fmt_bytes(310_000_000), "310 MB"); assert_eq!(fmt_bytes(140_000), "140 KB"); }
    #[test] fn rate() { assert_eq!(fmt_rate(1_200_000), "1.2 MB/s"); }
    #[test] fn first_push_is_zero() { let mut m = RateMeter::new(); let t = Instant::now(); assert_eq!(m.push(RawStats{bytes_in:500,bytes_out:5}, t), Rates{down_bps:0,up_bps:0}); }
    #[test] fn rate_over_two_seconds() { let mut m = RateMeter::new(); let t = Instant::now(); m.push(RawStats{bytes_in:0,bytes_out:0}, t); assert_eq!(m.push(RawStats{bytes_in:2000,bytes_out:400}, t+Duration::from_secs(2)), Rates{down_bps:1000,up_bps:200}); }
    #[test] fn counter_reset_gives_zero_rate() { let mut m = RateMeter::new(); let t = Instant::now(); m.push(RawStats{bytes_in:9000,bytes_out:9000}, t); assert_eq!(m.push(RawStats{bytes_in:10,bytes_out:10}, t+Duration::from_secs(1)), Rates{down_bps:0,up_bps:0}); }
}
