pub type V = [f32; 3];

pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale3(a: V, k: f32) -> V {
    a.map(|x| x * k)
}
pub fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: V) -> V {
    let l = dot(a, a).sqrt();
    if l > 0.0 { scale3(a, 1.0 / l) } else { a }
}
pub fn mix(a: V, b: V) -> V {
    scale3(add(a, b), 0.5)
}

pub fn bounds(ps: &[V]) -> (V, V) {
    ps.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
        ([0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k])))
    })
}

/// The point of a triangle nearest to `p`.
pub fn near(p: V, t: &[V; 3]) -> V {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = dot(n, n);
    if l > 0.0 {
        let q = sub(p, scale3(n, dot(sub(p, t[0]), n) / l));
        if (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(q, t[i])), n) >= 0.0) {
            return q;
        }
    }
    let on = |a: V, b: V| {
        let d = sub(b, a);
        let l = dot(d, d);
        let k = if l > 0.0 {
            (dot(sub(p, a), d) / l).clamp(0.0, 1.0)
        } else {
            0.0
        };
        add(a, scale3(d, k))
    };
    let far = |q: V| dot(sub(q, p), sub(q, p));
    [on(t[0], t[1]), on(t[1], t[2]), on(t[2], t[0])]
        .into_iter()
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
        .unwrap()
}
