//! The brim that peels off, in place of the slicer's own, for each thing on a plate that gets an outer brim. Where the slicer may
//! choose, tall things on a small foot get one.

use crate::colored::{around, moved};
use std::ops::Range;
use studio3d_ready::{plate::Plate, solid::Solid};
use studio3d_shape::{brim, kernel::Flat};
use studio3d_spools::py::{Obj, at, or_text};

pub const NOTE: &str = "The brim touches the part only at small points. Peel it off after printing.";
/// How near the edge of the plate it may come, in mm.
const EDGE: f64 = 3.0;
/// The slicer may choose. That is how it is when nothing is said, too.
const AUTO: &str = "auto_brim";
/// How wide it is when nobody said.
const WIDE: f64 = 5.0;

/// Gives back how many got one. The others keep the brim of the slicer, if they have one.
/// `by` is how far all of it moves on the plate when it is written.
pub fn stand(plate: &mut Plate, parts: &[Solid], by: [f64; 3], bed: &[f64; 3], preset: &Obj) -> usize {
    if at(preset, "fins")["brim_points"] == "0" {
        return 0;
    }
    let process = at(preset, "process");
    plate.settings.resize_with(plate.groups.len(), Obj::new);
    let said = |own: &Obj, k: &str| or_text(own.get(k).unwrap_or(&process[k]));
    let number = |own: &Obj, k: &str| said(own, k).parse::<f64>().unwrap_or(0.0);
    let wants = |own: &Obj| {
        ["outer_only", AUTO, ""].contains(&said(own, "brim_type").as_str()) && number(own, "raft_layers") <= 0.0
    };
    if !plate.settings.iter().any(wants) {
        return 0;
    }
    let first = Some(number(&Obj::new(), "initial_layer_print_height")).filter(|h| *h > 0.0);
    let first = first.unwrap_or(0.2);
    let whole = |i: usize, g: &Range<usize>| {
        let mut all = parts[g.clone()].to_vec();
        all.extend(plate.fins.iter().filter(|f| f.under == i).map(|f| f.solid.clone()));
        brim::foot(&all, first)
    };
    let feet: Vec<Option<Flat>> = plate.groups.iter().enumerate().map(|(i, g)| whole(i, g)).collect();
    let inside = [EDGE - by[0], EDGE - by[1], bed[0] - EDGE - by[0], bed[1] - EDGE - by[1]];
    let mut done = vec![];
    for i in 0..feet.len() {
        let own = &plate.settings[i];
        let (true, Some(foot)) = (wants(own), &feet[i]) else {
            continue;
        };
        let (lo, hi) = around(&parts[plate.groups[i].clone()]);
        if said(own, "brim_type") != "outer_only" && !brim::sways(foot, hi[2] - lo[2]) {
            continue;
        }
        let mut others: Vec<Flat> = done.clone();
        others.extend((0..feet.len()).filter(|j| *j != i).filter_map(|j| feet[j].clone()));
        let wide = Some(number(own, "brim_width")).filter(|w| *w > 0.0).unwrap_or(WIDE);
        let Some((edge, place)) = brim::around(foot, &Flat::all(&others), wide, inside, first) else {
            continue;
        };
        if plate.stand(i, moved(&edge.points, &edge.faces, [0.0, 0.0, -by[2]]), true) {
            plate.settings[i].insert("brim_type".into(), "no_brim".into());
            done.push(place);
        }
    }
    done.len()
}
