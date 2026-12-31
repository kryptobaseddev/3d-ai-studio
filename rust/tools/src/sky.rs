//! Where the stars are, seen from a place at a time.

use crate::Said;
use serde_json::Value;
use std::{f64::consts::PI, fs, path::Path};

pub struct Sky {
    /// right ascension and declination in degrees, and how faint
    pub stars: Vec<[f64; 3]>,
    pub lines: Vec<Vec<[f64; 2]>>,
}

fn numbers<const N: usize>(v: &Value) -> Vec<[f64; N]> {
    let one = |r: &Value| -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for (i, to) in out.iter_mut().enumerate() {
            *to = r.get(i)?.as_f64()?;
        }
        Some(out)
    };
    v.as_array().into_iter().flatten().filter_map(one).collect()
}

impl Sky {
    pub fn read(data: &Path) -> Said<Self> {
        let text = fs::read_to_string(data.join("sky.json")).map_err(|_| "the list of stars is missing")?;
        let all: Value = serde_json::from_str(&text).map_err(|_| "the list of stars can't be read")?;
        Ok(Self {
            stars: numbers(&all["stars"]),
            lines: all["lines"].as_array().into_iter().flatten().map(numbers).collect(),
        })
    }
}

/// Days since noon on January 1, 2000, UTC. None if that isn't a date and a time.
pub fn days(date: &str, time: &str, offset: f64) -> Option<f64> {
    let number = |s: &str, most: usize| {
        (1..=most)
            .contains(&s.len())
            .then(|| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<i64>().ok()))
            .flatten()?
    };
    let mut d = date.trim().split('-');
    let (year, month, day) = (d.next()?, number(d.next()?, 2)?, number(d.next()?, 2)?);
    let y = number(year, 4).filter(|y| *y > 0 && year.len() == 4 && d.next().is_none())?;
    let (h, m) = if time.is_empty() {
        ("22", "00")
    } else {
        time.trim().split_once(':')?
    };
    let (h, m) = (number(h, 2)?, number(m, 2)?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let long = match month {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1..=long).contains(&day) || h > 23 || m > 59 {
        return None;
    }
    // counted from a March 1, so the leap day comes last
    let (yy, mm) = if month > 2 { (y, month - 3) } else { (y - 1, month + 9) };
    let whole = 365 * yy + yy / 4 - yy / 100 + yy / 400 + (153 * mm + 2) / 5 + day - 1 - 730_425;
    Some(whole as f64 + (h as f64 - offset - 12.0 + m as f64 / 60.0) / 24.0)
}

/// The sky from one place, drawn on a flat circle.
pub struct View {
    turn: f64,
    lat: f64,
    r: f64,
}

impl View {
    pub fn new(days: f64, lat: f64, lon: f64, r: f64) -> Self {
        Self {
            turn: (280.460_618_37 + 360.985_647_366_29 * days + lon)
                .rem_euclid(360.0)
                .to_radians(),
            lat: lat.to_radians(),
            r,
        }
    }

    /// (x, y, how high above the horizon). Straight up is the middle, and east is left, because you look up.
    pub fn at(&self, ra: f64, dec: f64) -> (f64, f64, f64) {
        let (turned, dec, lat) = (self.turn - ra.to_radians(), dec.to_radians(), self.lat);
        let high = (dec.sin() * lat.sin() + dec.cos() * lat.cos() * turned.cos()).asin();
        let from_north =
            (-dec.cos() * turned.sin()).atan2(dec.sin() * lat.cos() - dec.cos() * turned.cos() * lat.sin());
        let r = self.r * ((PI / 2.0 - high) / 2.0).tan();
        (-r * from_north.sin(), r * from_north.cos(), high)
    }
}
