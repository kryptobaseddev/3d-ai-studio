//! Draws shaded triangles with hidden surfaces removed. Same sums as `picture` in tools/export.py.

type P = [f64; 3];

/// Longer than this on screen and a triangle is halved, as in the original.
const LONG: f64 = 48.0;
const HALVINGS: u8 = 12;

pub struct Canvas {
    w: i64,
    h: i64,
    depth: Vec<f64>,
    pub rgb: Vec<u8>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, background: u8) -> Self {
        Self {
            w: w as i64,
            h: h as i64,
            depth: vec![f64::NEG_INFINITY; w * h],
            rgb: vec![background; w * h * 3],
        }
    }

    /// `x` and `y` are pixels with y going up, `z` grows towards the viewer.
    pub fn triangle(&mut self, corners: [P; 3], shade: f64, color: [f64; 3]) {
        let pixel = color.map(|c| (c * shade) as u8);
        let mut todo = vec![(corners, HALVINGS)];
        while let Some((t, left)) = todo.pop() {
            let side = (0..2).map(|a| {
                let (lo, hi) = range(&t, a);
                hi - lo
            });
            if left > 0 && side.fold(0.0, f64::max) > LONG {
                let (a, b) = halve(&t);
                todo.push((a, left - 1));
                todo.push((b, left - 1));
            } else {
                self.fill(&t, pixel);
            }
        }
    }

    fn fill(&mut self, [a, b, d]: &[P; 3], pixel: [u8; 3]) {
        let den = (b[1] - d[1]) * (a[0] - d[0]) + (d[0] - b[0]) * (a[1] - d[1]);
        if !den.is_finite() || den.abs() < 1e-9 {
            return;
        }
        let t = [*a, *b, *d];
        let ((x0, x1), (y0, y1)) = (range(&t, 0), range(&t, 1));
        let (x0, x1) = ((x0.floor() as i64).max(0), (x1.ceil() as i64).min(self.w - 1));
        let (y0, y1) = ((y0.floor() as i64).max(0), (y1.ceil() as i64).min(self.h - 1));
        for py in y0..=y1 {
            let fy = py as f64;
            for px in x0..=x1 {
                let fx = px as f64;
                let u = ((b[1] - d[1]) * (fx - d[0]) + (d[0] - b[0]) * (fy - d[1])) / den;
                let v = ((d[1] - a[1]) * (fx - d[0]) + (a[0] - d[0]) * (fy - d[1])) / den;
                if u >= -1e-3 && v >= -1e-3 && u + v <= 1.001 {
                    let z = u * a[2] + v * b[2] + (1.0 - u - v) * d[2];
                    let at = ((self.h - 1 - py) * self.w + px) as usize;
                    if z > self.depth[at] {
                        self.depth[at] = z;
                        self.rgb[at * 3..at * 3 + 3].copy_from_slice(&pixel);
                    }
                }
            }
        }
    }
}

fn range(t: &[P; 3], axis: usize) -> (f64, f64) {
    let v = [t[0][axis], t[1][axis], t[2][axis]];
    (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]))
}

/// Splits at the middle of the longest edge.
fn halve(t: &[P; 3]) -> ([P; 3], [P; 3]) {
    let len = |i: usize| -> f64 {
        let (p, q) = (t[i], t[(i + 1) % 3]);
        (0..3).map(|a| (p[a] - q[a]).powi(2)).sum::<f64>()
    };
    let l = [len(0), len(1), len(2)];
    let i = if l[0] >= l[1] && l[0] >= l[2] {
        0
    } else if l[1] >= l[2] {
        1
    } else {
        2
    };
    let (p, q, o) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
    let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, (p[2] + q[2]) / 2.0];
    ([p, mid, o], [mid, q, o])
}
