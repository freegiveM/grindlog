//! Hybrid logical clock versions: `<ms:13>.<counter:4>.<node:8 hex>`.
//! Fixed width, so comparing the strings gives the same order as [`Version`].

use std::fmt;
use std::str::FromStr;

use crate::error::{ProtoError, Result, invalid};

pub const MAX_COUNTER: u16 = 9999;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub ms: u64,
    pub counter: u16,
    pub node: u32,
}

impl Version {
    /// Node id: the first 8 hex digits of the device id.
    pub fn node_from_device_id(device_id: &str) -> Result<u32> {
        let hex: String = device_id
            .chars()
            .filter(char::is_ascii_hexdigit)
            .take(8)
            .collect();
        if hex.len() != 8 {
            return Err(invalid("device id needs at least 8 hex digits"));
        }
        u32::from_str_radix(&hex, 16).map_err(|_| invalid("bad device id"))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:013}.{:04}.{:08x}", self.ms, self.counter, self.node)
    }
}

impl FromStr for Version {
    type Err = ProtoError;

    fn from_str(s: &str) -> Result<Self> {
        let bad = || invalid(format!("bad version {s:?}"));
        let mut it = s.split('.');
        let (Some(ms), Some(c), Some(n), None) = (it.next(), it.next(), it.next(), it.next())
        else {
            return Err(bad());
        };
        let digits = |x: &str, len: usize| x.len() == len && x.bytes().all(|b| b.is_ascii_digit());
        let hex = n.len() == 8 && n.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !digits(ms, 13) || !digits(c, 4) || !hex {
            return Err(bad());
        }
        Ok(Self {
            ms: ms.parse().map_err(|_| bad())?,
            counter: c.parse().map_err(|_| bad())?,
            node: u32::from_str_radix(n, 16).map_err(|_| bad())?,
        })
    }
}

/// Per-device clock. Persist [`Clock::last`] so versions stay monotonic across restarts.
#[derive(Clone, Debug)]
pub struct Clock {
    node: u32,
    last: Version,
}

impl Clock {
    pub fn new(node: u32, last: Option<Version>) -> Self {
        let last = last.unwrap_or(Version {
            ms: 0,
            counter: 0,
            node,
        });
        Self { node, last }
    }

    pub fn last(&self) -> Version {
        self.last
    }

    /// Version for a local write. Sorts after everything this clock has issued or
    /// observed, and after `known` (the row's current version), even if the wall
    /// clock went backwards.
    pub fn tick(&mut self, now_ms: u64, known: Option<Version>) -> Version {
        let floor = known.map_or(self.last, |k| k.max(self.last));
        let (mut ms, mut counter) = if now_ms > floor.ms {
            (now_ms, 0)
        } else {
            (floor.ms, floor.counter + 1)
        };
        if counter > MAX_COUNTER {
            ms += 1;
            counter = 0;
        }
        self.last = Version {
            ms,
            counter,
            node: self.node,
        };
        self.last
    }

    /// Fold in a version received from another device.
    pub fn observe(&mut self, seen: Version) {
        if seen > self.last {
            self.last = seen;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NODE: u32 = 0xabcd_ef01;

    fn v(ms: u64, counter: u16, node: u32) -> Version {
        Version { ms, counter, node }
    }

    #[test]
    fn formats_parses_and_rejects_malformed() {
        let x = v(1_733_300_000_123, 42, NODE);
        let s = x.to_string();
        assert_eq!(s, "1733300000123.0042.abcdef01");
        assert_eq!(s.parse::<Version>().unwrap(), x);
        for bad in [
            "",
            "1.0.0",
            "1733300000123.0042.ABCDEF01",
            "1733300000123.10000.abcdef01",
            "1733300000123.0042.abcdef01.0",
            "173330000012x.0042.abcdef01",
        ] {
            assert!(bad.parse::<Version>().is_err(), "{bad}");
        }
    }

    #[test]
    fn string_order_matches_version_order() {
        let vs = [
            v(1000, 2, 1),
            v(999, 9999, u32::MAX),
            v(1000, 2, 0xa),
            v(1000, 10, 0),
            v(10_000, 0, 0),
        ];
        let mut by_ord = vs.to_vec();
        by_ord.sort();
        let mut by_str: Vec<String> = vs.iter().map(ToString::to_string).collect();
        by_str.sort();
        let ord_str: Vec<String> = by_ord.iter().map(ToString::to_string).collect();
        assert_eq!(ord_str, by_str);
    }

    #[test]
    fn tick_is_monotonic_even_when_the_wall_clock_goes_back() {
        let mut c = Clock::new(NODE, None);
        let a = c.tick(1000, None);
        assert_eq!(a, v(1000, 0, NODE));
        let b = c.tick(1000, None);
        assert_eq!(b, v(1000, 1, NODE));
        let back = c.tick(400, None);
        assert_eq!(back, v(1000, 2, NODE));
        assert!(c.tick(2000, None) > back);
    }

    #[test]
    fn tick_sorts_after_a_newer_known_version() {
        let mut c = Clock::new(NODE, None);
        let known = v(5000, 7, 1);
        let x = c.tick(1200, Some(known));
        assert_eq!(x, v(5000, 8, NODE));
        assert!(x.to_string() > known.to_string());

        let mut c = Clock::new(NODE, None);
        c.observe(v(9000, 3, 2));
        assert!(c.tick(100, None) > v(9000, 3, 2));
    }

    #[test]
    fn counter_overflow_moves_to_the_next_millisecond() {
        let mut c = Clock::new(NODE, Some(v(10, MAX_COUNTER, NODE)));
        assert_eq!(c.tick(5, None), v(11, 0, NODE));
    }

    #[test]
    fn node_comes_from_device_id() {
        assert_eq!(
            Version::node_from_device_id("0193a1b2-c3d4-7000-8000-000000000001").unwrap(),
            0x0193_a1b2
        );
        assert!(Version::node_from_device_id("xyz").is_err());
    }
}
