//! Joining and cutting closed shapes. The one place that knows which library does it.

use manifold3d::{CrossSection, FillRule, JoinType, Manifold};
use studio3d_ready::solid::{Face, Solid};

pub struct Body(Manifold);

impl Body {
    /// None when it is not closed. Turned the right way out if it was inside out.
    pub fn of(s: &Solid) -> Option<Self> {
        let turned = s.volume() < 0.0;
        let corners = |&[a, b, c]: &Face| if turned { [c, b, a] } else { [a, b, c] };
        let faces: Vec<u64> = s.faces.iter().flat_map(corners).map(|i| i as u64).collect();
        let m = Manifold::from_mesh_f64(&s.points.concat(), 3, &faces).ok()?;
        (!m.is_empty()).then_some(Self(m))
    }

    /// The same with the numbers of an STL file, half as exact, and with edges left out that are too short for those.
    pub fn coarse(s: &Solid) -> Option<Self> {
        let points: Vec<f32> = s.points.iter().flatten().map(|x| *x as f32).collect();
        let faces: Vec<u32> = s.faces.iter().flatten().map(|i| *i as u32).collect();
        let m = Manifold::from_mesh_f32(&points, 3, &faces).ok()?;
        (!m.is_empty()).then_some(Self(m))
    }

    /// The skin where `inside` goes through zero, in a box from the origin to `to`.
    pub fn skin(inside: impl Fn(f64, f64, f64) -> f64, to: [f64; 3], edge: f64) -> Self {
        Self(Manifold::from_sdf_seq(inside, ([0.0; 3], to), edge, 0.0, -1.0))
    }

    pub fn all(parts: &[Self]) -> Self {
        let parts: Vec<Manifold> = parts.iter().map(|p| p.0.clone()).collect();
        Self(Manifold::batch_union(&parts))
    }

    pub fn union(parts: &[&Self]) -> Self {
        let parts: Vec<Manifold> = parts.iter().map(|p| p.0.clone()).collect();
        Self(Manifold::batch_union(&parts))
    }

    pub fn shared(&self, other: &Self) -> Self {
        Self(self.0.intersection(&other.0))
    }

    pub fn without(&self, other: &Self) -> Self {
        Self(self.0.difference(&other.0))
    }

    /// Fewer triangles, none of them further than this from the real shape.
    pub fn lighter(&self, off: f64) -> Self {
        Self(self.0.simplify(off))
    }

    /// What a flat cut at this height shows.
    pub fn cut(&self, z: f64) -> Flat {
        Flat(self.0.slice_to_cross_section(z))
    }

    pub fn volume(&self) -> f64 {
        self.0.volume()
    }

    pub fn lumps(&self) -> Vec<Self> {
        self.0.decompose().into_iter().map(Self).collect()
    }

    pub fn solid(&self) -> Solid {
        let (points, wide, faces) = self.0.to_mesh_f64();
        Solid {
            points: points.chunks_exact(wide.max(3)).map(|p| [p[0], p[1], p[2]]).collect(),
            faces: faces.as_chunks::<3>().0.iter().map(|f| f.map(|i| i as i64)).collect(),
        }
    }
}

/// A flat drawing.
#[derive(Clone)]
pub struct Flat(CrossSection);

impl Flat {
    pub fn empty() -> Self {
        Self(CrossSection::empty())
    }

    /// The area inside these lines, whichever way they turn.
    pub fn of(line: &[[f64; 2]]) -> Self {
        Self(CrossSection::from_simple_polygon_with_fill_rule(
            line,
            FillRule::EvenOdd,
        ))
    }

    pub fn all(parts: &[Self]) -> Self {
        let parts: Vec<CrossSection> = parts.iter().map(|p| p.0.clone()).collect();
        Self(CrossSection::batch_union(&parts))
    }

    pub fn shared(&self, other: &Self) -> Self {
        Self(self.0.intersection(&other.0))
    }

    pub fn without(&self, other: &Self) -> Self {
        Self(self.0.difference(&other.0))
    }

    /// Wider all round by this much, with round corners. Below zero: narrower.
    pub fn grow(&self, by: f64) -> Self {
        Self(self.0.offset(by, JoinType::Round, 2.0, 48))
    }

    /// Fewer corners, none of them further than this from the real line.
    pub fn simpler(&self, off: f64) -> Self {
        Self(self.0.simplify(off))
    }

    /// Without its holes.
    pub fn filled(&self) -> Self {
        Self::all(&self.lines().iter().map(|l| Self::of(l)).collect::<Vec<_>>())
    }

    pub fn pieces(&self) -> Vec<Self> {
        self.0.decompose().into_iter().map(Self).collect()
    }

    pub fn area(&self) -> f64 {
        self.0.area()
    }

    pub fn has(&self, [x, y]: [f64; 2]) -> bool {
        self.0.winding_number(x, y) != 0
    }

    pub fn lines(&self) -> Vec<Vec<[f64; 2]>> {
        self.0.to_polygons()
    }

    /// `h` high, from the plate.
    pub fn raised(&self, h: f64) -> Body {
        Body(Manifold::extrude(&self.0, h))
    }
}

/// The faces that fill an outline, as places in it. It may turn either way.
pub fn fill(outline: &[[f64; 2]]) -> Option<Vec<[usize; 3]>> {
    let n = outline.len();
    let area: f64 = (0..n)
        .map(|i| (outline[i], outline[(i + 1) % n]))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    let turned = area < 0.0;
    let mut line = outline.to_vec();
    if turned {
        line.reverse();
    }
    let faces = manifold3d::triangulation::triangulate_polygons(&[line], -1.0)?;
    let at = |i: u32| if turned { n - 1 - i as usize } else { i as usize };
    Some(faces.iter().map(|f| f.map(at)).collect())
}
