use super::{flat::Mesh, slice::Plane, *};
use studio3d_ready::{hull::V, solid::Solid};
use studio3d_shape::{kernel::Body, together};

fn obj(v: Value) -> Obj {
    v.as_object().cloned().unwrap_or_default()
}

/// A flat outline made `high` thick.
fn block(outline: &[[f64; 2]], z: f64, high: f64) -> Solid {
    let n = outline.len() as i64;
    let mut points: Vec<V> = outline.iter().map(|p| [p[0], p[1], z]).collect();
    points.extend(outline.iter().map(|p| [p[0], p[1], z + high]));
    let mut faces = vec![];
    for f in studio3d_shape::kernel::fill(outline).unwrap() {
        let f = f.map(|i| i as i64);
        faces.push([f[2], f[1], f[0]]);
        faces.push(f.map(|i| i + n));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        faces.push([i, j, j + n]);
        faces.push([i, j + n, i + n]);
    }
    let s = Solid { points, faces };
    assert!(s.volume() > 0.0);
    s
}

fn rect(x0: f64, x1: f64, y0: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn disc(r: f64) -> Vec<[f64; 2]> {
    (0..96)
        .map(|i| f64::from(i) * std::f64::consts::TAU / 96.0)
        .map(|t| [r * t.cos(), r * t.sin()])
        .collect()
}

fn cut(a: &Solid, b: &Solid) -> Solid {
    Body::of(a).unwrap().without(&Body::of(b).unwrap()).solid()
}

fn join(a: &Solid, b: &Solid) -> Solid {
    Body::of(a).unwrap().shared(&Body::of(a).unwrap()).volume();
    Body::union(&[&Body::of(a).unwrap(), &Body::of(b).unwrap()]).solid()
}

#[test]
fn an_arm_bends_as_the_textbook_says() {
    // 20 mm long, 1.5 thick, 6 wide, pushed 1 mm: F = E w t³ y / 4 L³, and the root stretches 1.5 t y / L²
    let m = Mesh::of(&[rect(0.0, 20.0, 0.0, 1.5)]).unwrap().only([0.0, 0.0]);
    let held: Vec<usize> = (0..m.nodes.len()).filter(|i| m.nodes[*i][0] < 1e-9).collect();
    let tip = m.near([20.0, 1.5]);
    let b = m
        .bend(
            1000.0,
            6.0,
            &[vec![(tip, [0.0, 1.0], 1.0)], flat::hold(&held).to_vec()].concat(),
            None,
            &[([20.0, 1.5], 1.0)],
        )
        .unwrap();
    let force = 1000.0 * 6.0 * 1.5f64.powi(3) / (4.0 * 8000.0);
    assert!((b.forces[0] / force - 1.0).abs() < 0.04, "{} {force}", b.forces[0]);
    let pull = 1000.0 * 1.5 * 1.5 / 400.0;
    assert!((b.along.0 / pull - 1.0).abs() < 0.12, "{} {pull}", b.along.0);
    assert!(b.along.1[0] < 0.5);
}

#[test]
fn a_ring_opens_as_the_textbook_says() {
    // a thin ring cut open, pulled apart at the cut: opening = 3 π F R³ / E I, and the back bends by 2 F R
    let (r, t, n) = (20.0, 1.0, 180);
    let arc = |r: f64| {
        (0..=n)
            .map(move |i| (1.0 + 358.0 * f64::from(i) / f64::from(n)).to_radians())
            .map(move |a| [r * a.cos(), r * a.sin()])
    };
    let mut l: Vec<[f64; 2]> = arc(r + t / 2.0).collect();
    l.extend(arc(r - t / 2.0).collect::<Vec<_>>().into_iter().rev());
    let m = Mesh::of(&[l]).unwrap().only([-r, 0.0]);
    let lips = [([r - t / 2.0, 0.34], 0.5), ([r - t / 2.0, -0.34], 0.5)];
    let (p, _) = Plastic::of("PETG").unwrap();
    let (f, at) = sizes::open_lips(p, &m, lips, [0.0, 1.0], 5.0, None).unwrap();
    let force = p.stiff * 5.0 * t.powi(3) / 12.0 / (3.0 * std::f64::consts::PI * r.powi(3));
    assert!((f.force / force - 1.0).abs() < 0.1, "{} {force}", f.force);
    let pull = 2.0 * force * r * 6.0 / (5.0 * t * t);
    assert!((f.along / pull - 1.0).abs() < 0.12, "{} {pull}", f.along);
    assert!(at[0][0] < -r + 1.0);
}

#[test]
fn a_cut_has_the_outline_of_the_part() {
    let s = cut(
        &block(&rect(-5.0, 5.0, -4.0, 4.0), 0.0, 10.0),
        &block(&disc(2.0), -1.0, 12.0),
    );
    let on = Plane::new([0.0, 0.0, 5.0], [0.0, 0.0, 1.0]).unwrap();
    let loops = on.cut(&s);
    assert_eq!(loops.len(), 2);
    assert!(!flat::inside(&loops, [0.0, 0.0]) && flat::inside(&loops, [3.0, 3.0]) && !flat::inside(&loops, [6.0, 0.0]));
}

#[test]
fn a_short_thick_arm_cracks_and_the_fix_holds() {
    let mut a =
        obj(json!({"joint": "snap_arm", "material": "PETG", "long_mm": 8, "thick_mm": 2, "wide_mm": 8, "catch_mm": 1}));
    let r = sizes(&a).unwrap();
    assert_eq!(r["verdict"], "fails", "{r}");
    let fixes = r["fixes"].as_array().unwrap();
    let long = fixes.iter().find(|f| f["change"] == "long_mm").unwrap();
    a["long_mm"] = long["to"].clone();
    let r = sizes(&a).unwrap();
    assert!(
        r["facts"]["life"]["still_good_percent"].as_f64().unwrap() >= 95.0,
        "{r}"
    );
    // PLA stands less of it than PETG, and layers that are pulled apart stand least
    let bad = |m: &str, printed: &str| {
        let a = obj(
            json!({"joint": "snap_arm", "material": m, "printed": printed, "long_mm": 20, "thick_mm": 1.6, "wide_mm": 8, "catch_mm": 1, "root_round_mm": 0.8}),
        );
        sizes(&a).unwrap()["facts"]["life"]["half_fail_by"]
            .as_f64()
            .unwrap_or(1e6)
    };
    assert!(bad("PLA", "lying") < bad("PETG", "lying"));
    assert!(bad("PETG", "upright") < bad("PETG", "lying") / 3.0);
}

#[test]
fn hinges_from_their_sizes() {
    let m3 = |hole: f64, knuckle: f64| {
        sizes(&obj(json!({"joint": "screw_hinge", "hole_mm": hole, "knuckle_mm": knuckle, "knuckle_wide_mm": 8, "through_mm": 20}))).unwrap()
    };
    let good = m3(3.4, 10.0);
    assert_eq!(good["verdict"], "good", "{good}");
    assert_eq!(good["facts"]["screw"], "M3 x 25");
    assert_eq!(m3(3.0, 10.0)["verdict"], "fails");
    assert_ne!(m3(3.4, 5.0)["verdict"], "good");
    let pip = |gap: f64, pin: f64, printed: &str| {
        sizes(&obj(json!({"joint": "printed_hinge", "gap_mm": gap, "pin_mm": pin, "knuckle_mm": pin + 5.0, "knuckle_wide_mm": 8, "printed": printed}))).unwrap()
    };
    assert_eq!(pip(0.3, 5.0, "lying")["verdict"], "good", "{}", pip(0.3, 5.0, "lying"));
    assert_eq!(pip(0.15, 5.0, "lying")["verdict"], "fails");
    assert_eq!(pip(0.3, 3.0, "upright")["verdict"], "fails");
}

#[test]
fn a_ring_over_a_screw_and_a_sprung_latch() {
    let clip = |mouth: f64| {
        sizes(&obj(
            json!({"joint": "clip", "wall_mm": 2, "mouth_mm": mouth, "wide_mm": 16}),
        ))
        .unwrap()
    };
    let life = |v: &Value| v["facts"]["life"]["still_good_percent"].as_f64().unwrap();
    assert!(life(&clip(2.8)) > life(&clip(2.0)), "{} {}", clip(2.8), clip(2.0));
    let latch = |squeeze: f64, past: f64| {
        sizes(&obj(json!({"joint": "spring_latch", "long_mm": 50, "thick_mm": 1.6, "wide_mm": 12, "squeeze_mm": squeeze, "past_center_deg": past}))).unwrap()
    };
    assert_eq!(latch(1.3, 12.0)["verdict"], "good", "{}", latch(1.3, 12.0));
    assert_eq!(latch(0.3, 12.0)["verdict"], "fails");
    assert_eq!(latch(1.3, 2.0)["verdict"], "fails");
}

/// A plate that turns around z on a knuckle, beside one that stands still. `back` is where the still one begins.
fn lid(back: f64) -> (Solid, Solid) {
    let hole = block(&disc(1.7), -1.0, 40.0);
    let m = join(
        &block(&disc(5.0), 8.4, 10.0),
        &block(&rect(0.0, 30.0, -5.0, 0.0), 8.4, 10.0),
    );
    let low = block(&disc(5.0), 0.0, 8.0);
    let high = block(&disc(5.0), 18.8, 8.0);
    let wall = block(&rect(-20.0, -back, -20.0, 20.0), 0.0, 26.8);
    let arm = |z: f64| block(&rect(-back - 1.0, 0.0, -2.0, 2.0), z, 8.0);
    let f = [low, high, arm(0.0), arm(18.8)].iter().fold(wall, |a, b| join(&a, b));
    (cut(&m, &hole), cut(&f, &hole))
}

#[test]
fn a_lid_that_turns_free_and_one_that_catches() {
    let ask = obj(json!({"axis_at": [0, 0, 0], "axis_along": "z", "open_deg": 90}));
    let (m, f) = lid(5.5);
    let r = swing(&m, &f, &ask).unwrap();
    assert_eq!(r["verdict"], "good", "{r}");
    let h = &r["facts"]["hinge"];
    assert_eq!(h["knuckles"].as_array().unwrap().len(), 3);
    assert!((h["side_gap_mm"].as_f64().unwrap() - 0.4).abs() < 0.02, "{h}");
    assert!(
        (h["knuckles"][1]["hole_mm"].as_f64().unwrap() - 3.4).abs() < 0.02,
        "{h}"
    );
    assert!(
        (h["knuckles"][1]["wall_mm"].as_f64().unwrap() - 3.3).abs() < 0.05,
        "{h}"
    );
    // 0.08 mm of room, as in the first pen case
    let (m, f) = lid(5.08);
    let r = swing(&m, &f, &ask).unwrap();
    assert_eq!(r["verdict"], "fails", "{r}");
    assert!(r["problems"][0].as_str().unwrap().starts_with("Only 0.08 mm"), "{r}");
    // and one that runs into it
    let (m, f) = lid(5.5);
    let r = swing(
        &m,
        &f,
        &obj(json!({"axis_at": [0, 0, 0], "axis_along": "z", "open_deg": 170})),
    )
    .unwrap();
    assert_eq!(r["verdict"], "fails");
    assert!(r["facts"]["opens_freely_to_deg"].as_f64().unwrap() > 90.0);
    // from one file
    let (one, rest) = pick(&together(&[m.clone(), f.clone()]), [29.0, -2.0, 12.0]).unwrap();
    assert!((one.volume() - m.volume()).abs() < 1e-3 && (rest.volume() - f.volume()).abs() < 1e-3);
    assert!(pick(&m, [0.0; 3]).is_err());
}

#[test]
fn a_latch_from_its_file() {
    // the ring from above as a shape, and the same answer as from its sizes
    let mut ring = cut(&block(&disc(3.65), 0.0, 16.0), &block(&disc(1.65), -1.0, 18.0));
    ring = cut(&ring, &block(&rect(0.0, 5.0, -1.35, 1.35), -1.0, 18.0));
    let of_file = bend(
        &ring,
        &obj(json!({"pin_at": [0, 0, 8], "pin_leaves": "x", "across": "z"})),
    )
    .unwrap();
    let of_sizes = sizes(&obj(
        json!({"joint": "clip", "hole_mm": 3.3, "wall_mm": 2, "mouth_mm": 2.7, "wide_mm": 16}),
    ))
    .unwrap();
    let n = |v: &Value, k: &str| v["facts"][k].as_f64().unwrap();
    assert!((n(&of_file, "mouth_mm") - 2.7).abs() < 0.01, "{of_file}");
    assert!((n(&of_file, "wide_mm") - 16.0).abs() < 0.3, "{of_file}");
    assert!(
        (n(&of_file, "stretch_percent") / n(&of_sizes, "stretch_percent") - 1.0).abs() < 0.15,
        "{of_file} {of_sizes}"
    );
    // an arm on a block
    let arm = join(
        &block(&rect(0.0, 20.0, 0.0, 1.6), 0.0, 8.0),
        &block(&rect(-5.0, 0.01, -5.0, 6.0), 0.0, 8.0),
    );
    let r = bend(&arm, &obj(json!({"push_at": [20, 1.6, 4], "push_mm": [0, -1, 0], "held_from": [-5, -5, 0], "held_to": [-3, 6, 8], "across": "z"}))).unwrap();
    let want = 1110.0 * 8.0 * 1.6f64.powi(3) / (4.0 * 8000.0);
    assert!((n(&r, "aside_n") / want - 1.0).abs() < 0.2, "{r} {want}");
    assert!(r["facts"]["hardest_at"][0].as_f64().unwrap() < 1.0, "{r}");
}

#[test]
fn asked_wrongly() {
    for (a, why) in [
        (json!({}), "joint is one of"),
        (json!({"joint": "snap_arm", "long_mm": 10}), "thick_mm is missing"),
        (
            json!({"joint": "screw_hinge", "material": "PLA-CF", "knuckle_mm": 9, "knuckle_wide_mm": 8}),
            "fibers",
        ),
        (
            json!({"joint": "clip", "wall_mm": 2, "mouth_mm": 3.2, "wide_mm": 5}),
            "nothing snaps",
        ),
    ] {
        let e = sizes(&obj(a)).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
}
