//! Making one closed solid of whatever came in.

use crate::{Said, extents, kernel::Body, near, rebuild, shells, sound, split, together};
use std::collections::HashMap;
use studio3d_ready::solid::{Edge, Edges, Face, Sets, Solid, end, holes, start};

const REPAIRED: &str = "The surface had gaps, which were repaired.";
const REBUILT: &str = "The surface was too broken to repair, so it was rebuilt as one solid. Tiny details are softer.";
const LOOSE: &str = "The shape was in loose pieces, so it was rebuilt as one solid.";

type Noted = (Solid, Option<String>);

/// Closes every simple gap with a fan of triangles, leaving the rest of the surface untouched.
fn cap(s: &Solid) -> Solid {
    let mut out = s.clone();
    let open: Vec<Edge> = Edges::of(&s.faces)
        .groups()
        .filter(|g| g.len() == 1)
        .map(|g| (start(&s.faces, g[0].1), end(&s.faces, g[0].1)))
        .collect();
    let mut sets = Sets((0..s.points.len()).collect());
    for e in &open {
        sets.join(e.0 as usize, e.1 as usize);
    }
    let mut gaps: Vec<Vec<Edge>> = vec![];
    let mut place = HashMap::new();
    for e in &open {
        let at = *place.entry(sets.find(e.0 as usize)).or_insert_with(|| {
            gaps.push(vec![]);
            gaps.len() - 1
        });
        gaps[at].push(*e);
    }
    for gap in gaps {
        let rings = holes(&gap);
        if rings.iter().map(Vec::len).sum::<usize>() != gap.len() {
            continue; // tangled: leave it to the rebuild
        }
        for ring in rings {
            let n = out.points.len() as i64;
            let many = ring.len() as f64;
            let middle = [0, 1, 2].map(|a| ring.iter().map(|i| s.points[*i as usize][a]).sum::<f64>() / many);
            out.points.push(middle);
            out.faces
                .extend((0..ring.len()).map(|k| [ring[k], ring[(k + 1) % ring.len()], n]));
        }
    }
    out.wind();
    outward(&mut out);
    out
}

/// Turns every closed skin that is inside out.
fn outward(s: &mut Solid) {
    for g in shells(s).into_iter().filter(|g| g.len() >= 4) {
        let faces: Vec<Face> = g.iter().map(|f| s.faces[*f]).collect();
        let skin = crate::only(s, &g);
        if skin.closed() == (true, true) && skin.volume() < 0.0 {
            for (f, [a, b, c]) in g.iter().zip(faces) {
                s.faces[*f] = [c, b, a];
            }
        }
    }
}

/// Repairs gently first; rebuilds only when that isn't enough. None: it was fine.
pub fn make_solid(s: &Solid) -> Said<Option<(Solid, String)>> {
    if sound(s) {
        return Ok(None);
    }
    let mut fixed = cap(s);
    if !sound(&fixed) {
        fixed = s.clone();
        fixed.repair();
    }
    // a "repair" that threw most of the shape away is not a repair
    let kept = near(extents(&fixed), extents(s), 0.05, 1e-8) && fixed.faces.len() * 2 > s.faces.len();
    Ok(Some(if kept && sound(&fixed) {
        (fixed, REPAIRED.into())
    } else {
        (rebuild(s)?, REBUILT.into())
    }))
}

/// All of them as one. None when one of them is no solid.
fn union(parts: &[Solid]) -> Option<Solid> {
    let ready: Vec<Body> = parts
        .iter()
        .map(|p| Body::of(p).filter(|_| sound(p)))
        .collect::<Option<_>>()?;
    let out = Body::all(&ready).solid();
    (!out.faces.is_empty()).then_some(out)
}

/// AI-made models come as overlapping skins: fuses them, and drops loose crumbs. None: it was one piece.
pub fn one_piece(s: &Solid) -> Said<Option<Noted>> {
    let mut parts = split(s);
    if parts.len() <= 1 {
        return Ok(None);
    }
    parts.retain(sound);
    let mut parts = union(&parts).map(|u| split(&u)).unwrap_or_default();
    if parts.is_empty() {
        return Ok(Some((rebuild(s)?, Some(LOOSE.into()))));
    }
    let size = |p: &Solid| p.volume().abs();
    parts.sort_by(|a, b| size(b).total_cmp(&size(a)));
    let all = parts.len();
    let least = 0.01 * size(&parts[0]);
    parts.retain(|p| size(p) > least);
    let gone = all - parts.len();
    let note = (gone > 0).then(|| format!("{gone} loose crumbs were removed."));
    Ok(Some((together(&parts), note)))
}

/// What a modeling program left on its table, as one solid, or as separate ones when they don't touch.
pub fn join(parts: Vec<Solid>) -> Said<Noted> {
    let (mut note, mut all) = (None, vec![]);
    for p in parts {
        let p = match make_solid(&p)? {
            Some((fixed, said)) => {
                note.get_or_insert(said);
                fixed
            }
            None => p,
        };
        let skins = split(&p);
        if skins.iter().any(|x| x.volume() <= 0.0) {
            all.push(p); // an inside-out skin is a hollow: keep it
        } else {
            all.extend(skins);
        }
    }
    match all.len() {
        0 => Err("no shape was found".into()),
        1 => Ok((all.remove(0), note)),
        _ => Ok((union(&all).map_or_else(|| rebuild(&together(&all)), Ok)?, note)),
    }
}
