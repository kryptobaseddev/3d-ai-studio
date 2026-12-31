//! Setting the pieces of a design side by side on the plate. Twin of `lay_out` in `tools/core.py`.

use crate::space::{V, sub};

const GAP: f64 = 6.0;
/// How wide each printer's plate is, in mm (easy/settings.py, PRINTERS).
const WIDE: [f64; 2] = [330.0, 256.0];

struct Group<'a> {
    piece: &'a str,
    low: V,
    high: V,
}

/// Where each part of a design goes. A part is its piece and its lowest and highest corner; parts of one piece stay
/// together, and all of them do when they are `together`.
pub fn lay_out(parts: &[(String, [f64; 6])], together: bool) -> Vec<V> {
    let mut groups: Vec<Group> = vec![];
    let mut which = vec![];
    for (piece, b) in parts {
        let piece = if together { "" } else { piece.as_str() };
        let (low, high) = ([b[0], b[1], b[2]], [b[3], b[4], b[5]]);
        let i = groups.iter().position(|g| g.piece == piece).unwrap_or(groups.len());
        if i == groups.len() {
            groups.push(Group { piece, low, high });
        }
        let g = &mut groups[i];
        for k in 0..3 {
            g.low[k] = g.low[k].min(low[k]);
            g.high[k] = g.high[k].max(high[k]);
        }
        which.push(i);
    }
    let moves = match &groups[..] {
        [] => vec![],
        [g] => vec![[-(g.low[0] + g.high[0]) / 2.0, -(g.low[1] + g.high[1]) / 2.0, -g.low[2]]],
        _ => several(&groups),
    };
    which.into_iter().map(|i| moves[i]).collect()
}

fn several(groups: &[Group]) -> Vec<V> {
    let size = |g: &Group| sub(g.high, g.low);
    let widest = groups.iter().map(|g| size(g)[0]).fold(f64::MIN, f64::max) + GAP;
    let area: f64 = groups.iter().map(|g| (size(g)[0] + GAP) * (size(g)[1] + GAP)).sum();
    let first = (area.sqrt() * 1.25).min(240.0).max(widest);
    let tries: Vec<_> = [first, 150.0, 200.0, 250.0, 300.0]
        .iter()
        .map(|w| rows(groups, w.max(widest)))
        .collect();
    let long = |t: &(Vec<V>, [f64; 2])| t.1[0].max(t.1[1]);
    let fits = tries.iter().filter(|t| WIDE.iter().any(|b| long(t) <= b - 6.0));
    let best = fits.reduce(|a, b| if long(b) < long(a) { b } else { a });
    best.unwrap_or(&tries[0]).0.clone()
}

/// In rows at most this wide, the deepest first: where each group goes, and how much room they take.
fn rows(groups: &[Group], wide: f64) -> (Vec<V>, [f64; 2]) {
    let mut order: Vec<usize> = (0..groups.len()).collect();
    let deep = |i: usize| groups[i].high[1] - groups[i].low[1];
    order.sort_by(|a, b| deep(*b).total_cmp(&deep(*a)));
    let mut moves = vec![[0.0; 3]; groups.len()];
    let (mut x, mut y, mut row) = (0.0, 0.0, 0.0_f64);
    let mut span = [f64::MIN; 2];
    for i in order {
        let (g, d) = (&groups[i], deep(i));
        let w = g.high[0] - g.low[0];
        if x > 0.0 && x + w > wide {
            (x, y, row) = (0.0, y + row + GAP, 0.0);
        }
        moves[i] = [x - g.low[0], y - g.low[1], -g.low[2]];
        span = [span[0].max(x + w), span[1].max(y + d)];
        (x, row) = (x + w + GAP, row.max(d));
    }
    for m in &mut moves {
        m[0] -= span[0] / 2.0;
        m[1] -= span[1] / 2.0;
    }
    (moves, span)
}
