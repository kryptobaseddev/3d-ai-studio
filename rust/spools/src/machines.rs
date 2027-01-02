//! The Bambu Lab printers this app knows, and what it must know of each to be safe with it. What people read about them is in
//! docs/knowledge/printers.json, which can change without a new version; nothing here may.

/// How the printer finds out how it pushes filament round a corner (flow dynamics).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flow {
    /// it measures that itself at the start of a print
    Auto,
    /// a person prints a tower and looks
    Tower,
}

pub struct Machine {
    /// as in data/print_tables.json
    pub key: &'static str,
    pub name: &'static str,
    /// Bambu Lab's own codes for it, as in sliced files
    pub codes: &'static [&'static str],
    /// how its serial number starts
    pub serial: &'static str,
    pub bed_max: i64,
    pub nozzle_max: i64,
    /// no walls or door: drafts reach the print
    pub open: bool,
    /// the plate moves to and fro
    pub bed_moves: bool,
    /// its camera sends single pictures, where others send a video
    pub stills: bool,
    /// where it looks for a file we sent. None: starting a print was never tried on one, so the app doesn't
    pub place: Option<&'static str>,
    /// what it can measure by itself, for its calibration command
    pub measures: &'static [Measure],
    pub flow: Flow,
    /// more than one nozzle at a time, which the app can't get prints ready for yet
    pub slices: bool,
}

/// One part of the printer's own calibration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Measure {
    Level,
    Vibration,
    Noise,
}

impl Measure {
    /// Its bit in the command.
    pub fn bit(self) -> i64 {
        match self {
            Self::Level => 1 << 1,
            Self::Vibration => 1 << 2,
            Self::Noise => 1 << 3,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Level => "the plate's height",
            Self::Vibration => "vibration",
            Self::Noise => "motor noise",
        }
    }
}

use Flow::{Auto, Tower};
use Measure::{Level, Noise, Vibration};

const BOTH: &[Measure] = &[Level, Vibration];
const ALL: &[Measure] = &[Level, Vibration, Noise];

const fn closed(
    key: &'static str,
    name: &'static str,
    codes: &'static [&'static str],
    serial: &'static str,
    bed_max: i64,
    nozzle_max: i64,
) -> Machine {
    Machine {
        key,
        name,
        codes,
        serial,
        bed_max,
        nozzle_max,
        open: false,
        bed_moves: false,
        stills: false,
        place: None,
        measures: BOTH,
        flow: Auto,
        slices: true,
    }
}

const fn a_series(
    key: &'static str,
    name: &'static str,
    codes: &'static [&'static str],
    serial: &'static str,
    bed_max: i64,
) -> Machine {
    Machine {
        open: true,
        bed_moves: true,
        stills: true,
        measures: ALL,
        ..closed(key, name, codes, serial, bed_max, 300)
    }
}

const fn two_nozzles(
    key: &'static str,
    name: &'static str,
    codes: &'static [&'static str],
    serial: &'static str,
    bed_max: i64,
    nozzle_max: i64,
) -> Machine {
    Machine {
        slices: false,
        ..closed(key, name, codes, serial, bed_max, nozzle_max)
    }
}

pub const ALL_MACHINES: [Machine; 15] = [
    Machine {
        place: Some("ftp:///"),
        ..closed("h3c", "H3C", &["N10", "N10-V2"], "32X", 120, 350)
    },
    Machine {
        place: Some("file:///sdcard/"),
        ..a_series("a1", "A1", &["N2S"], "039", 100)
    },
    a_series("a1m", "A1 mini", &["N1"], "030", 80),
    a_series("a2l", "A2L", &["N9"], "26A", 80),
    Machine {
        open: true,
        stills: true,
        flow: Tower,
        ..closed("p1p", "P1P", &["C11"], "01S", 100, 300)
    },
    Machine {
        stills: true,
        flow: Tower,
        ..closed("p1s", "P1S", &["C12"], "01P", 100, 300)
    },
    closed("p2s", "P2S", &["N7", "N7-V2"], "22E", 110, 300),
    closed("p3c", "P3C", &["N11", "N11-V2"], "331", 110, 300),
    closed("x1c", "X1C", &["BL-P001"], "00M", 110, 300),
    closed("h2s", "H2S", &["O1S", "O1S-V2"], "093", 120, 350),
    Machine {
        slices: false,
        ..closed("x1e", "X1E", &["C13"], "03W", 110, 320)
    },
    two_nozzles("h2c", "H2C", &["O1C2"], "31B", 120, 350),
    two_nozzles("h2d", "H2D", &["O1D"], "094", 120, 350),
    two_nozzles("h2dp", "H2D Pro", &[], "239", 120, 350),
    two_nozzles("x2d", "X2D", &["N6"], "", 110, 300),
];

/// By the app's short name, or the name people use: "h3c", "A1 mini", "Bambu Lab P1S".
pub fn machine(name: &str) -> Option<&'static Machine> {
    let plain = |s: &str| {
        s.to_lowercase()
            .replace("bambu", "")
            .replace("lab", "")
            .replace([' ', '-', '_'], "")
    };
    let name = match plain(name).as_str() {
        "x1carbon" => "x1c".to_string(),
        n => n.to_string(),
    };
    ALL_MACHINES.iter().find(|m| m.key == name || plain(m.name) == name)
}

pub fn by_code(code: &str) -> Option<&'static Machine> {
    ALL_MACHINES.iter().find(|m| m.codes.contains(&code))
}

pub fn by_serial(serial: &str) -> Option<&'static Machine> {
    let first = serial.get(..3)?;
    ALL_MACHINES.iter().find(|m| m.serial == first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_found_by_any_of_its_names() {
        for (said, key) in [
            ("H3C", "h3c"),
            ("Bambu Lab A1 mini", "a1m"),
            ("a1m", "a1m"),
            ("X1 Carbon", "x1c"),
            ("bambu-a1", "a1"),
            ("Bambu Lab H2D Pro", "h2dp"),
        ] {
            assert_eq!(machine(said).map(|m| m.key), Some(key), "{said}");
        }
        assert!(machine("Prusa MK4").is_none());
        assert_eq!(by_code("N10-V2").map(|m| m.key), Some("h3c"));
        assert_eq!(by_serial("01P00A000000000").map(|m| m.key), Some("p1s"));
        assert!(by_serial("").is_none());
    }

    #[test]
    fn none_is_mixed_up_with_another() {
        for (i, a) in ALL_MACHINES.iter().enumerate() {
            for b in &ALL_MACHINES[i + 1..] {
                assert!(
                    a.key != b.key && (a.serial.is_empty() || a.serial != b.serial),
                    "{} {}",
                    a.name,
                    b.name
                );
                assert!(a.codes.iter().all(|c| !b.codes.contains(c)), "{} {}", a.name, b.name);
            }
        }
    }
}
