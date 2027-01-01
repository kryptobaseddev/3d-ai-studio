//! Paint on a triangle mesh. A triangle that is only partly painted is split, the way Bambu Studio's 3MF files describe it
//! (`paint_color`), so what is painted here is what gets sliced.
//!
//! Colors are filament numbers from 1. 0 is unpainted, which prints in the part's own color.

use crate::geo::{V, add, cross, dot, mix, near, norm, scale3, sub};
use std::collections::HashMap;

const NONE: u32 = u32::MAX;
const DEEPEST: u32 = 24;
type Tri = [V; 3];

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Leaf(u8),
    /// `sides` sides are halved (1 to 3). `at` is the corner the halving starts from.
    Split {
        sides: u8,
        at: u8,
        kids: Vec<Node>,
    },
}

/// The smaller triangles, in the order the file format lists them.
fn halves(t: &Tri, sides: u8, at: u8) -> Vec<Tri> {
    let (a, b, c) = (t[at as usize % 3], t[(at as usize + 1) % 3], t[(at as usize + 2) % 3]);
    match sides {
        1 => {
            let m = mix(b, c);
            vec![[a, b, m], [m, c, a]]
        }
        2 => {
            let (m, k) = (mix(a, b), mix(c, a));
            vec![[a, m, k], [m, b, k], [b, c, k]]
        }
        _ => {
            let (m, k, l) = (mix(a, b), mix(b, c), mix(c, a));
            vec![[a, m, l], [m, b, k], [k, c, l], [m, k, l]]
        }
    }
}

/// Long thin triangles are cut across, others into four.
fn best_split(t: &Tri) -> (u8, u8) {
    let len = |a: V, b: V| dot(sub(a, b), sub(a, b));
    let l = [len(t[1], t[2]), len(t[2], t[0]), len(t[0], t[1])];
    let long = (0..3).max_by(|&i, &j| l[i].total_cmp(&l[j])).unwrap();
    let short = l.iter().cloned().fold(f32::MAX, f32::min);
    if l[long] > 3.0 * short { (1, long as u8) } else { (3, 0) }
}

fn longest(t: &Tri) -> f32 {
    (0..3)
        .map(|i| dot(sub(t[i], t[(i + 1) % 3]), sub(t[i], t[(i + 1) % 3])))
        .fold(0.0, f32::max)
        .sqrt()
}

fn middle(t: &Tri) -> V {
    scale3(add(add(t[0], t[1]), t[2]), 1.0 / 3.0)
}

pub enum Shape {
    Ball {
        at: V,
        r: f32,
    },
    /// Everything between two heights along a direction.
    Band {
        along: V,
        from: f32,
        to: f32,
    },
}

enum Where {
    In,
    Out,
    Part,
}

impl Shape {
    fn has(&self, p: V) -> bool {
        match self {
            Shape::Ball { at, r } => dot(sub(p, *at), sub(p, *at)) <= r * r,
            Shape::Band { along, from, to } => (*from..=*to).contains(&dot(p, *along)),
        }
    }
    fn meets(&self, t: &Tri) -> Where {
        if t.iter().all(|&p| self.has(p)) {
            return Where::In;
        }
        let out = match self {
            Shape::Ball { at, r } => {
                let q = sub(near(*at, t), *at);
                dot(q, q) > r * r
            }
            Shape::Band { along, from, to } => {
                let d = t.map(|p| dot(p, *along));
                d.iter().all(|x| x < from) || d.iter().all(|x| x > to)
            }
        };
        if out { Where::Out } else { Where::Part }
    }
}

impl Node {
    fn paint(&mut self, t: &Tri, shape: &Shape, color: u8, fine: f32, depth: u32) {
        match shape.meets(t) {
            Where::Out => return,
            Where::In => {
                *self = Node::Leaf(color);
                return;
            }
            Where::Part => {}
        }
        if let Node::Leaf(was) = self {
            if *was == color {
                return;
            }
            if longest(t) <= fine || depth >= DEEPEST {
                if shape.has(middle(t)) {
                    *self = Node::Leaf(color);
                }
                return;
            }
            let (sides, at) = best_split(t);
            *self = Node::Split {
                sides,
                at,
                kids: vec![Node::Leaf(*was); sides as usize + 1],
            };
        }
        if let Node::Split { sides, at, kids } = self {
            for (k, q) in kids.iter_mut().zip(halves(t, *sides, *at)) {
                k.paint(&q, shape, color, fine, depth + 1);
            }
        }
        self.join();
    }

    /// Four quarters of one color are one triangle again.
    fn join(&mut self) {
        if let Node::Split { kids, .. } = self
            && let Node::Leaf(c) = kids[0]
            && kids.iter().all(|k| *k == Node::Leaf(c))
        {
            *self = Node::Leaf(c);
        }
    }

    fn change(&mut self, to: &impl Fn(u8) -> u8) {
        match self {
            Node::Leaf(c) => *c = to(*c),
            Node::Split { kids, .. } => {
                kids.iter_mut().for_each(|k| k.change(to));
                self.join();
            }
        }
    }

    /// New colors for its leaves, in the order `leaves` gives them.
    fn give(&mut self, colors: &mut impl Iterator<Item = u8>) {
        match self {
            Node::Leaf(c) => *c = colors.next().unwrap_or(*c),
            Node::Split { kids, .. } => {
                kids.iter_mut().for_each(|k| k.give(colors));
                self.join();
            }
        }
    }

    fn any(&self, test: &impl Fn(u8) -> bool) -> bool {
        match self {
            Node::Leaf(c) => test(*c),
            Node::Split { kids, .. } => kids.iter().any(|k| k.any(test)),
        }
    }

    fn at(&self, t: &Tri, p: V) -> u8 {
        match self {
            Node::Leaf(c) => *c,
            Node::Split { sides, at, kids } => {
                let away = |q: &Tri| {
                    let d = sub(near(p, q), p);
                    dot(d, d)
                };
                let qs = halves(t, *sides, *at);
                let i = (0..qs.len())
                    .min_by(|&i, &j| away(&qs[i]).total_cmp(&away(&qs[j])))
                    .unwrap();
                kids[i].at(&qs[i], p)
            }
        }
    }

    fn leaves(&self, t: &Tri, out: &mut impl FnMut(&Tri, u8)) {
        match self {
            Node::Leaf(c) => out(t, *c),
            Node::Split { sides, at, kids } => {
                for (k, q) in kids.iter().zip(halves(t, *sides, *at)) {
                    k.leaves(&q, out);
                }
            }
        }
    }

    /// Four bits at a time: halved sides in the low two, the color or the starting corner in the high two. The smaller
    /// triangles follow, last one first. The text is written back to front.
    fn write(&self, bits: &mut Vec<u8>) {
        match self {
            Node::Leaf(c) if *c < 3 => bits.push(c << 2),
            Node::Leaf(c) if *c < 18 => bits.extend([0b1100, c - 3]),
            Node::Leaf(c) => {
                let more = c - 18;
                bits.extend([0b1100, 15, more & 15, more >> 4]);
            }
            Node::Split { sides, at, kids } => {
                bits.push(sides | at << 2);
                kids.iter().rev().for_each(|k| k.write(bits));
            }
        }
    }

    fn read(bits: &mut impl Iterator<Item = u8>, depth: u32) -> Option<Node> {
        let q = bits.next()?;
        let (sides, high) = (q & 3, q >> 2);
        if sides == 0 {
            return Some(Node::Leaf(match high {
                3 => match bits.next()? {
                    15 => 18u8.checked_add(bits.next()? | bits.next()? << 4)?,
                    n => 3 + n,
                },
                c => c,
            }));
        }
        if depth > 60 || high > 2 {
            return None;
        }
        let mut kids = (0..=sides)
            .map(|_| Node::read(bits, depth + 1))
            .collect::<Option<Vec<_>>>()?;
        kids.reverse();
        Some(Node::Split { sides, at: high, kids })
    }

    pub fn text(&self) -> String {
        let mut bits = vec![];
        self.write(&mut bits);
        bits.iter()
            .rev()
            .map(|b| char::from_digit(*b as u32, 16).unwrap().to_ascii_uppercase())
            .collect()
    }

    pub fn from_text(s: &str) -> Option<Node> {
        let bits = s
            .chars()
            .rev()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<Vec<_>>>()?;
        let mut it = bits.into_iter();
        let n = Node::read(&mut it, 0)?;
        it.next().is_none().then_some(n)
    }
}

pub struct Painter {
    raw: Vec<V>,
    /// The corners at the size the part prints, so a brush is as wide as it says.
    v: Vec<V>,
    f: Vec<[u32; 3]>,
    n: Vec<V>,
    /// The triangle across each side (corner i to i + 1).
    beside: Vec<[u32; 3]>,
    whole: Vec<u8>,
    split: HashMap<u32, Node>,
}

pub const SPLIT: u8 = 255;

impl Painter {
    pub fn new(raw: Vec<V>, f: Vec<[u32; 3]>) -> Self {
        let mut open: HashMap<(u32, u32), (u32, u8)> = HashMap::with_capacity(f.len() * 2);
        let mut beside = vec![[NONE; 3]; f.len()];
        for (i, t) in f.iter().enumerate() {
            for e in 0..3u8 {
                let (a, b) = (t[e as usize], t[(e as usize + 1) % 3]);
                match open.remove(&(b, a)) {
                    Some((j, k)) => {
                        beside[i][e as usize] = j;
                        beside[j as usize][k as usize] = i as u32;
                    }
                    None => {
                        open.insert((a, b), (i as u32, e));
                    }
                }
            }
        }
        let whole = vec![0; f.len()];
        let mut p = Painter {
            v: raw.clone(),
            raw,
            f,
            n: vec![],
            beside,
            whole,
            split: HashMap::new(),
        };
        p.size([1.0; 3]);
        p
    }

    /// The part's scale on the plate.
    pub fn size(&mut self, by: V) {
        self.v = self
            .raw
            .iter()
            .map(|p| [p[0] * by[0], p[1] * by[1], p[2] * by[2]])
            .collect();
        let turned = by[0] * by[1] * by[2] < 0.0;
        self.n = (0..self.f.len())
            .map(|i| {
                let t = self.tri(i);
                let n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                if turned { scale3(n, -1.0) } else { n }
            })
            .collect();
    }

    fn tri(&self, i: usize) -> Tri {
        self.f[i].map(|k| self.v[k as usize])
    }

    fn color_at(&self, i: usize, p: V) -> u8 {
        if self.whole[i] == SPLIT {
            self.split[&(i as u32)].at(&self.tri(i), p)
        } else {
            self.whole[i]
        }
    }

    fn node(&self, i: usize) -> Node {
        if self.whole[i] == SPLIT {
            self.split[&(i as u32)].clone()
        } else {
            Node::Leaf(self.whole[i])
        }
    }

    fn put(&mut self, i: usize, n: Node) {
        if let Node::Leaf(c) = n {
            self.whole[i] = c;
            self.split.remove(&(i as u32));
        } else {
            self.whole[i] = SPLIT;
            self.split.insert(i as u32, n);
        }
    }

    fn stamp(&mut self, i: usize, shape: &Shape, color: u8, fine: f32) -> bool {
        let t = self.tri(i);
        if let Where::Out = shape.meets(&t) {
            return false;
        }
        let mut n = self.node(i);
        n.paint(&t, shape, color, fine, 0);
        self.put(i, n);
        true
    }

    /// One dab of a round brush. It follows the surface from `face`, so it never comes out on the far side of a thin wall;
    /// `through` paints everything inside the ball instead.
    pub fn dab(&mut self, face: usize, at: V, r: f32, color: u8, through: bool) {
        if face >= self.f.len() {
            return;
        }
        let shape = Shape::Ball { at, r };
        let fine = (r / 8.0).clamp(0.15, 0.5);
        if through {
            (0..self.f.len()).for_each(|i| {
                self.stamp(i, &shape, color, fine);
            });
            return;
        }
        let (mut todo, from) = (vec![face as u32], self.n[face]);
        let mut seen = std::collections::HashSet::from([face as u32]);
        while let Some(i) = todo.pop() {
            if !self.stamp(i as usize, &shape, color, fine) {
                continue;
            }
            for j in self.beside[i as usize] {
                if j != NONE && dot(self.n[j as usize], from) > -0.1 && seen.insert(j) {
                    todo.push(j);
                }
            }
        }
    }

    pub fn band(&mut self, along: V, from: f32, to: f32, color: u8) {
        let shape = Shape::Band {
            along: norm(along),
            from: from.min(to),
            to: from.max(to),
        };
        (0..self.f.len()).for_each(|i| {
            self.stamp(i, &shape, color, 0.2);
        });
    }

    /// Color the surface around a point until a corner sharper than `degrees`, or another color.
    pub fn fill(&mut self, face: usize, at: V, degrees: f32, color: u8) {
        if face >= self.f.len() {
            return;
        }
        let was = self.node(face).at(&self.tri(face), at);
        if was == color {
            return;
        }
        let flat = degrees.to_radians().cos() - 1e-4;
        let mut todo = vec![face as u32];
        let mut seen = vec![false; self.f.len()];
        seen[face] = true;
        while let Some(i) = todo.pop() {
            let mut n = self.node(i as usize);
            n.change(&|c| if c == was { color } else { c });
            self.put(i as usize, n);
            for j in self.beside[i as usize] {
                if j == NONE || seen[j as usize] || dot(self.n[i as usize], self.n[j as usize]) < flat {
                    continue;
                }
                seen[j as usize] = true;
                if self.node(j as usize).any(&|c| c == was) {
                    todo.push(j);
                }
            }
        }
    }

    /// Color every triangle that faces within `degrees` of a direction.
    pub fn facing(&mut self, way: V, degrees: f32, color: u8) {
        let (way, least) = (norm(way), degrees.to_radians().cos() - 1e-4);
        for i in 0..self.f.len() {
            if dot(self.n[i], way) >= least {
                self.put(i, Node::Leaf(color));
            }
        }
    }

    pub fn triangle(&mut self, face: usize, color: u8) {
        if face < self.f.len() {
            self.put(face, Node::Leaf(color));
        }
    }

    pub fn all(&mut self, color: u8) {
        self.whole.fill(color);
        self.split.clear();
    }

    /// `to[c]` is the new number of color c.
    pub fn swap(&mut self, to: &[u8]) {
        let new = |c: u8| to.get(c as usize).copied().unwrap_or(c);
        self.whole
            .iter_mut()
            .filter(|c| **c != SPLIT)
            .for_each(|c| *c = new(*c));
        for i in self.split.keys().copied().collect::<Vec<_>>() {
            let mut n = self.node(i as usize);
            n.change(&new);
            self.put(i as usize, n);
        }
    }

    /// The color of every triangle; SPLIT where `pieces` has it in smaller ones.
    pub fn colors(&self) -> &[u8] {
        &self.whole
    }

    /// The smaller triangles of the partly painted ones, unscaled, and their colors.
    pub fn pieces(&self) -> (Vec<f32>, Vec<u8>) {
        let (mut at, mut colors) = (vec![], vec![]);
        let mut keys: Vec<_> = self.split.keys().copied().collect();
        keys.sort_unstable();
        for i in keys {
            let t = self.f[i as usize].map(|k| self.raw[k as usize]);
            self.split[&i].leaves(&t, &mut |q, c| {
                q.iter().for_each(|p| at.extend(p));
                colors.push(c);
            });
        }
        (at, colors)
    }

    /// Spots smaller than `most` mm2 get the color that is around most of them. Gives back how many there were.
    pub fn gaps(&mut self, most: f32) -> usize {
        type Side = [[u32; 3]; 2];
        // -0 and 0 are the same place
        let name = |p: V| p.map(|x| (x + 0.0).to_bits());
        let side = |a: V, b: V| -> Side {
            if name(a) < name(b) {
                [name(a), name(b)]
            } else {
                [name(b), name(a)]
            }
        };
        let (mut all, mut color): (Vec<Tri>, Vec<u8>) = (vec![], vec![]);
        for i in 0..self.f.len() {
            self.node(i).leaves(&self.tri(i), &mut |t, c| {
                all.push(*t);
                color.push(c);
            });
        }
        let (mut sides, mut corners): (HashMap<Side, Vec<usize>>, std::collections::HashSet<_>) = Default::default();
        for (i, t) in all.iter().enumerate() {
            for e in 0..3 {
                sides.entry(side(t[e], t[(e + 1) % 3])).or_default().push(i);
                corners.insert(name(t[e]));
            }
        }
        // what lies beside what, and how long they touch. A side can have smaller triangles on the other side of it
        let mut touch: Vec<(usize, usize, f32)> = vec![];
        for (i, t) in all.iter().enumerate() {
            let mut todo: Vec<(V, V)> = (0..3).map(|e| (t[e], t[(e + 1) % 3])).collect();
            while let Some((a, b)) = todo.pop() {
                let there = sides.get(&side(a, b)).into_iter().flatten().filter(|j| **j != i);
                let long = dot(sub(a, b), sub(a, b)).sqrt();
                let had = touch.len();
                touch.extend(there.map(|j| (i, *j, long)));
                let m = mix(a, b);
                if touch.len() == had && name(m) != name(a) && name(m) != name(b) && corners.contains(&name(m)) {
                    todo.extend([(a, m), (m, b)]);
                }
            }
        }
        let mut spot: Vec<usize> = (0..all.len()).collect();
        fn top(spot: &mut [usize], mut i: usize) -> usize {
            while spot[i] != i {
                spot[i] = spot[spot[i]];
                i = spot[i];
            }
            i
        }
        for &(i, j, _) in touch.iter().filter(|(i, j, _)| color[*i] == color[*j]) {
            let (a, b) = (top(&mut spot, i), top(&mut spot, j));
            spot[a] = b;
        }
        let of: Vec<usize> = (0..all.len()).map(|i| top(&mut spot, i)).collect();
        let mut area = vec![0.0f32; all.len()];
        for (i, t) in all.iter().enumerate() {
            let k = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            area[of[i]] += dot(k, k).sqrt() / 2.0;
        }
        let mut round: HashMap<(usize, usize), f32> = HashMap::new();
        for &(i, j, long) in &touch {
            let (a, b) = (of[i], of[j]);
            if a != b && area[a] < most {
                // seen from both sides when both are as small, which changes nothing
                *round.entry((a, b)).or_default() += long;
                if area[b] < most {
                    *round.entry((b, a)).or_default() += long;
                }
            } else if a != b && area[b] < most {
                *round.entry((b, a)).or_default() += long;
            }
        }
        // the smallest first, so specks inside a spot go with it; a spot takes what its neighbor has by then
        let mut near: HashMap<usize, Vec<(usize, f32)>> = HashMap::new();
        for ((a, b), long) in round {
            near.entry(a).or_default().push((b, long));
        }
        let mut small: Vec<(usize, Vec<(usize, f32)>)> = near.into_iter().collect();
        small.sort_by(|a, b| area[a.0].total_cmp(&area[b.0]).then(a.0.cmp(&b.0)));
        let mut new: HashMap<usize, u8> = HashMap::new();
        let mut done = 0;
        for (a, beside) in small {
            let mut per = [0.0f32; 256];
            for (b, long) in beside {
                per[*new.get(&b).unwrap_or(&color[b]) as usize] += long;
            }
            let best = (0..256).max_by(|x, y| per[*x].total_cmp(&per[*y])).unwrap() as u8;
            if best != color[a] {
                new.insert(a, best);
                done += 1;
            }
        }
        if done > 0 {
            let mut colors = (0..all.len())
                .map(|i| *new.get(&of[i]).unwrap_or(&color[i]))
                .collect::<Vec<_>>()
                .into_iter();
            for i in 0..self.f.len() {
                let mut n = self.node(i);
                n.give(&mut colors);
                self.put(i, n);
            }
        }
        done
    }

    /// Painted area per color in mm2, unpainted first.
    pub fn areas(&self) -> Vec<f32> {
        let mut out = vec![0.0f32; 1];
        let mut count = |t: &Tri, c: u8| {
            if out.len() <= c as usize {
                out.resize(c as usize + 1, 0.0);
            }
            let k = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            out[c as usize] += dot(k, k).sqrt() / 2.0;
        };
        for i in 0..self.f.len() {
            self.node(i).leaves(&self.tri(i), &mut count);
        }
        out
    }

    /// One code for each triangle, in order: `4*12,,8` is twelve times "4", one unpainted, one "8". Empty when nothing is painted.
    pub fn save(&self) -> String {
        if self.split.is_empty() && self.whole.iter().all(|c| *c == 0) {
            return String::new();
        }
        let mut out: Vec<String> = vec![];
        let mut last: Option<(String, usize)> = None;
        let mut flush = |l: Option<(String, usize)>| {
            if let Some((s, n)) = l {
                out.push(if n > 1 { format!("{s}*{n}") } else { s });
            }
        };
        for i in 0..self.f.len() {
            let s = if self.whole[i] == 0 {
                String::new()
            } else {
                self.node(i).text()
            };
            match &mut last {
                Some((t, n)) if *t == s => *n += 1,
                _ => flush(last.replace((s, 1))),
            }
        }
        flush(last);
        out.join(",")
    }

    /// False if the text doesn't belong to this mesh; the paint is then left as it was.
    pub fn load(&mut self, s: &str) -> bool {
        if s.is_empty() {
            self.all(0);
            return true;
        }
        let mut all = Vec::with_capacity(self.f.len());
        for run in s.split(',') {
            let (code, n) = run.split_once('*').map_or((run, Some(1)), |(c, n)| (c, n.parse().ok()));
            let node = if code.is_empty() {
                Some(Node::Leaf(0))
            } else {
                Node::from_text(code)
            };
            let (Some(n), Some(node)) = (n, node) else { return false };
            if all.len() + n > self.f.len() {
                return false;
            }
            all.extend(std::iter::repeat_n(node, n));
        }
        if all.len() != self.f.len() {
            return false;
        }
        self.all(0);
        all.into_iter().enumerate().for_each(|(i, n)| self.put(i, n));
        true
    }

    /// Take over the paint of another version of the same part, wherever its surface is still there. Triangles it doesn't
    /// reach keep what they have, so several old parts can be taken one after the other.
    pub fn take(&mut self, old: &Painter) {
        let cells = Cells::new(old);
        for i in 0..self.f.len() {
            let (t, n) = (self.tri(i), self.n[i]);
            let node = cells.copy(old, &t, n, 0);
            if node != Node::Leaf(0) {
                self.put(i, node);
            }
        }
    }
}

/// Old triangles by the 2 mm box they touch, to find the one under a point.
struct Cells(HashMap<[i32; 3], Vec<u32>>, f32);

impl Cells {
    fn new(p: &Painter) -> Self {
        let mut size = 2.0f32;
        let (lo, hi) = crate::geo::bounds(&p.v);
        size = size.max((0..3).map(|k| hi[k] - lo[k]).fold(0.0, f32::max) / 128.0);
        let mut m: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        for i in 0..p.f.len() {
            let t = p.tri(i);
            let (lo, hi) = crate::geo::bounds(&t);
            let a = lo.map(|x| ((x - 0.05) / size).floor() as i32);
            let b = hi.map(|x| ((x + 0.05) / size).floor() as i32);
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        // a large slanted triangle spans many boxes it never touches
                        let c = [x, y, z].map(|k| (k as f32 + 0.5) * size);
                        let q = sub(near(c, &t), c);
                        if dot(q, q) <= size * size {
                            m.entry([x, y, z]).or_default().push(i as u32);
                        }
                    }
                }
            }
        }
        Cells(m, size)
    }

    /// The triangle of the old part under `p`, if its surface is still there.
    fn under(&self, old: &Painter, p: V, n: V) -> Option<usize> {
        let near_by = self.0.get(&p.map(|x| (x / self.1).floor() as i32))?;
        let away = |i: u32| {
            let q = sub(near(p, &old.tri(i as usize)), p);
            dot(q, q)
        };
        near_by
            .iter()
            .copied()
            .filter(|&i| dot(old.n[i as usize], n) > 0.9)
            .map(|i| (i, away(i)))
            .filter(|x| x.1 < 0.0025)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0 as usize)
    }

    fn copy(&self, old: &Painter, t: &Tri, n: V, depth: u32) -> Node {
        let m = middle(t);
        // corners sit on the edge of two colors, so look a little inside
        let at = [m, t[0], t[1], t[2], mix(t[0], t[1]), mix(t[1], t[2]), mix(t[2], t[0])];
        let look = at.map(|p| {
            let p = add(scale3(p, 0.96), scale3(m, 0.04));
            self.under(old, p, n).map(|i| (i, old.color_at(i, p)))
        });
        let color = |x: &Option<(usize, u8)>| x.map_or(0, |y| y.1);
        let first = color(&look[0]);
        let same = look.iter().all(|x| color(x) == first);
        // the same old triangle, one color: nothing smaller can hide in it
        let one = look.iter().all(|x| match (x, &look[0]) {
            (Some(a), Some(b)) => a.0 == b.0 && old.whole[a.0] != SPLIT,
            _ => false,
        });
        let size = longest(t);
        if one && same || size <= 0.3 || depth >= DEEPEST || same && size <= 1.5 {
            return Node::Leaf(first);
        }
        let (sides, at) = best_split(t);
        let kids = halves(t, sides, at)
            .iter()
            .map(|q| self.copy(old, q, n, depth + 1))
            .collect();
        let mut node = Node::Split { sides, at, kids };
        node.join();
        node
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_spots_take_the_color_around_them() {
        let mut p = cube();
        let top = (0..p.f.len()).find(|&i| p.n[i][2] > 0.9).unwrap();
        let all = p.areas()[0];
        p.dab(top, [6.0, 10.0, 20.0], 5.0, 2, false);
        let big = p.areas()[2];
        p.dab(top, [6.0, 10.0, 20.0], 1.0, 0, false); // a hole in it
        p.dab(top, [16.0, 10.0, 20.0], 1.0, 3, true); // and a speck beside it
        assert_eq!(p.gaps(1.0), 0);
        assert_eq!(p.gaps(5.0), 2);
        let now = p.areas();
        assert!(
            (now[2] - big).abs() < 0.01 && now.get(3).is_none_or(|a| *a == 0.0),
            "{now:?} {big}"
        );
        assert!((now[0] + now[2] - all).abs() < 0.05);
        assert_eq!(p.gaps(200.0), 1);
        assert_eq!(p.save(), "");
        // what is all there is stays, however small
        assert_eq!(p.gaps(1e6), 0);
    }

    fn cube() -> Painter {
        let v = (0..8)
            .map(|i| {
                [
                    (i & 1) as f32 * 20.0,
                    (i >> 1 & 1) as f32 * 20.0,
                    (i >> 2) as f32 * 20.0,
                ]
            })
            .collect();
        let f = [
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
        ];
        Painter::new(v, f.to_vec())
    }

    #[test]
    fn codes_match_the_file_format() {
        for (c, s) in [(1, "4"), (2, "8"), (3, "0C"), (4, "1C"), (16, "DC"), (17, "EC")] {
            assert_eq!(Node::Leaf(c).text(), s);
        }
        for c in 0..=60 {
            assert_eq!(Node::from_text(&Node::Leaf(c).text()), Some(Node::Leaf(c)));
        }
        assert_eq!(Node::from_text("7"), None);
        assert_eq!(Node::from_text("44"), None);
    }

    #[test]
    fn a_dab_covers_its_circle_and_stays_on_its_side() {
        let mut p = cube();
        p.dab(2, [10.0, 10.0, 20.0], 5.0, 2, false);
        let a = p.areas();
        assert!((a[2] - 25.0 * std::f32::consts::PI).abs() < 1.5, "{a:?}");
        assert_eq!(p.colors()[0], 0);
        let s = p.save();
        let mut q = cube();
        assert!(q.load(&s));
        assert_eq!(q.save(), s);
        assert!(!q.load("4*3"));
        assert_eq!(q.save(), s);
    }

    #[test]
    fn a_band_is_as_high_as_asked() {
        let mut p = cube();
        p.band([0.0, 0.0, 1.0], 5.0, 8.0, 3);
        assert!((p.areas()[3] - 240.0).abs() < 4.0, "{:?}", p.areas());
    }

    #[test]
    fn a_fill_stops_at_corners_and_colors() {
        let mut p = cube();
        p.fill(2, [10.0, 10.0, 20.0], 30.0, 1);
        assert!((p.areas()[1] - 400.0).abs() < 0.1);
        p.band([0.0, 0.0, 1.0], 9.0, 11.0, 2);
        p.fill(2, [10.0, 10.0, 20.0], 180.0, 3);
        let a = p.areas();
        assert!((a[3] - 400.0).abs() < 0.1 && a[1] == 0.0, "{a:?}");
    }

    #[test]
    fn scale_counts() {
        let mut p = cube();
        p.size([2.0, 1.0, 1.0]);
        p.dab(2, [20.0, 10.0, 20.0], 5.0, 1, false);
        assert!((p.areas()[1] - 25.0 * std::f32::consts::PI).abs() < 1.5);
    }

    #[test]
    fn paint_moves_to_a_changed_mesh() {
        let mut old = cube();
        old.dab(2, [10.0, 10.0, 20.0], 6.0, 2, false);
        old.facing([1.0, 0.0, 0.0], 10.0, 4);
        let want = old.areas();
        // the same cube with its corners in another order, so every triangle is a different one
        let v = (0..8)
            .map(|i| {
                [
                    (i >> 1 & 1) as f32 * 20.0,
                    (i & 1) as f32 * 20.0,
                    (i >> 2) as f32 * 20.0,
                ]
            })
            .collect();
        let f: Vec<[u32; 3]> = cube().f.iter().map(|t| [t[0], t[2], t[1]]).collect();
        let mut new = Painter::new(v, f);
        new.take(&old);
        let got = new.areas();
        assert!(
            (got[2] - want[2]).abs() < 3.0 && (got[4] - want[4]).abs() < 1.0,
            "{got:?} {want:?}"
        );
    }
}
