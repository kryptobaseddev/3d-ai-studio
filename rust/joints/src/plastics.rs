//! What printed plastic stands. Measured on printed test bars by others; the names of the sources are those in docs/knowledge/sources.json.

/// Millimeters, newtons and megapascals.
pub struct Plastic {
    /// stiffness
    pub stiff: f64,
    /// what it holds when pulled along its layers
    pub strong: f64,
    /// how far it stretches before it breaks, as a part of its length
    pub stretch: f64,
    /// A pull of `life.0 * openings ^ -life.1` breaks half of the bars. The bars were never fully let go between pulls.
    life: (f64, f64),
    /// the least pull in those tests, as a part of the most
    rest: f64,
    /// how much a line of it spreads into a gap beside it: usual, and how much that differs
    pub spread: (f64, f64),
    pub source: &'static str,
}

/// Between its layers a print holds about half: 15.3 against 31.3 MPa in PETG (`layer-pull`).
pub const ACROSS: f64 = 0.5;
/// How much lives differ between equal bars, as a power of ten (`petg-life`: 79, 125 and 193 thousand at one load).
pub const LUCK: f64 = 0.2;
/// Printed plastic on steel: 0.41 to 0.44 (`print-wear`).
pub const RUB: f64 = 0.42;
/// mm³ worn off for each newton and meter. Worked out from the depth of the track in `print-wear` with a track of 8 mm, so only its
/// size is right. It is on the high side.
pub const WEAR: f64 = 1e-3;
/// What is left of a spring's push after a long time under load: from sheets, 18 to 62% was gone in a day, warm and wet (`relax`).
pub const LEFT: (f64, f64) = (0.4, 0.8);

const PETG: Plastic = Plastic {
    stiff: 1110.0,
    strong: 32.9,
    stretch: 0.057,
    life: (387.0, 0.31),
    rest: 0.2,
    spread: (0.15, 0.045),
    source: "petg-life",
};
const PLA: Plastic = Plastic {
    stiff: 2451.0,
    strong: 54.9,
    stretch: 0.041,
    life: (139.0, 0.201),
    rest: 0.2,
    spread: (0.10, 0.04),
    source: "petg-life",
};
const ASA: Plastic = Plastic {
    stiff: 1423.0,
    strong: 31.7,
    stretch: 0.112,
    life: (61.0, 0.152),
    rest: 0.05,
    spread: (0.12, 0.045),
    source: "asa-life",
};
const PC: Plastic = Plastic {
    stiff: 1549.0,
    strong: 57.1,
    stretch: 0.096,
    life: (107.0, 0.247),
    rest: 0.05,
    spread: (0.12, 0.045),
    source: "asa-life",
};
const NYLON: Plastic = Plastic {
    stiff: 916.0,
    strong: 37.0,
    stretch: 0.354,
    life: (312.0, 0.274),
    rest: 0.05,
    spread: (0.15, 0.05),
    source: "asa-life",
};

impl Plastic {
    /// The plastic, and what to say when its numbers are borrowed.
    pub fn of(name: &str) -> Result<(&'static Self, Option<&'static str>), String> {
        let n = name.trim().to_uppercase();
        let none = |why: &str| Err(format!("There are no tests to go by for {n}: {why}"));
        if n.contains("CF") || n.contains("GF") {
            return none("fibers make it stiff and brittle. For parts that bend use PETG, ASA or nylon");
        }
        match n.split(['-', ' ', '+']).next().unwrap_or_default() {
            "" | "PETG" => Ok((&PETG, None)),
            "PLA" => Ok((&PLA, None)),
            "ASA" => Ok((&ASA, None)),
            "ABS" => Ok((&ASA, Some("The numbers are those of ASA, a close relative of ABS."))),
            "PC" => Ok((&PC, None)),
            "PA" | "PA6" | "PA12" | "NYLON" => Ok((&NYLON, Some("The numbers are those of nylon 12."))),
            "TPU" => none("it is so soft that a latch of it hardly holds. Use PETG"),
            _ => none("use PETG, PLA, ASA, ABS, PC or nylon"),
        }
    }

    /// How often a pull of this size can be repeated before half of the parts crack. The part is let go fully each time, which is
    /// harder on it than the tests were.
    pub fn openings(&self, pull: f64) -> f64 {
        let harder = (1.0 / (1.0 - self.rest)).sqrt();
        (pull.max(1e-6) * harder / self.life.0).powf(-1.0 / self.life.1)
    }
}
