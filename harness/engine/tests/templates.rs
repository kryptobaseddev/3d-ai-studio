use bambuly_engine::{Limit, build, files, font_folder, settings};
use serde_json::{Map, Value, json};

fn make(t: &Value, given: Value) -> Result<bambuly_engine::Design, String> {
    build(
        &t["recipe"],
        settings(t, given.as_object().unwrap_or(&Map::new()))?,
        &Limit::seconds(20.0).ctx,
        &font_folder(),
    )
}

fn sound(id: &str, d: &bambuly_engine::Design) {
    for p in &d.parts {
        let issues = springrep::check::check(&p.solid);
        assert!(issues.is_empty(), "{id} {}: {issues:?}", p.name);
        let (m, v) = (
            files::triangles(&springrep::ctx::Ctx::NONE, &p.solid, 0.01).unwrap(),
            springrep::measure::volume(&p.solid),
        );
        assert!(m.closed(), "{id} {}: the surface is open", p.name);
        assert!(
            (m.volume() / v - 1.0).abs() < 0.01,
            "{id} {}: triangles hold {} and the shape {v}",
            p.name,
            m.volume()
        );
    }
}

/// Every template that ships with the app is read as it is.
#[test]
fn shipped_templates() {
    let shipped = concat!(env!("CARGO_MANIFEST_DIR"), "/../studio3d/templates/shipped");
    let mut n = 0;
    for f in std::fs::read_dir(shipped).unwrap() {
        let f = f.unwrap().path().join("template.json");
        let t: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let id = t["id"].as_str().unwrap();
        let d = make(&t, json!({})).unwrap_or_else(|e| panic!("{id}: {e}"));
        sound(id, &d);
        let step = files::step(&d.parts, &[], id).unwrap();
        let back = springrep::step::read(step.as_bytes(), "back").unwrap();
        assert!(
            back.rejected.is_empty() && back.brep.face_count() > 0,
            "{id}: its STEP holds no solid"
        );
        n += 1;
    }
    assert!(n >= 16);
}

#[test]
fn new_shapes() {
    let t: Value = serde_json::from_str(include_str!("../examples/keepsake-box.json")).unwrap();
    for soft in [1, 5, 12] {
        sound("keepsake-box", &make(&t, json!({"soft": soft})).unwrap());
    }
    // known sizes: a ball, and a 40 x 30 x 20 block with every edge rounded by 3
    let one = |s: Value| {
        springrep::measure::volume(
            &make(&json!({"recipe": {"parts": [{"shape": s}]}}), json!({}))
                .unwrap()
                .parts[0]
                .solid,
        )
    };
    let pi = std::f64::consts::PI;
    assert!((one(json!({"op": "ball", "width": 20})) - 4000.0 * pi / 3.0).abs() < 1e-6);
    let r = 3.0;
    let (a, b, c) = (34.0, 24.0, 14.0);
    let want = a * b * c
        + 2.0 * r * (a * b + b * c + a * c)
        + pi * r * r * (a + b + c)
        + 4.0 / 3.0 * pi * r * r * r;
    let got = one(json!({"op": "round", "by": 3, "from": {"op": "box", "size": [40, 30, 20]}}));
    assert!((got - want).abs() < 1e-6, "{got} {want}");
}

/// A template from a stranger is only ever read.
#[test]
fn bad_files_are_refused() {
    let deep = (0..40).fold(
        json!({"op": "ball", "width": 1}),
        |s, _| json!({"op": "join", "of": [s]}),
    );
    for s in [
        json!({"op": "run", "of": []}),
        json!({"op": "ball", "width": "__import__('os').system('x')"}),
        json!({"op": "ball", "width": 1e9}),
        json!({"op": "ball", "width": 5, "file": "/etc/passwd"}),
        json!({"op": "ball"}),
        json!(7),
        deep,
        json!({"op": "box", "size": [1, 1, 1], "repeat": 1e9}),
        json!({"op": "round", "by": 50, "from": {"op": "box", "size": [4, 4, 4]}}),
    ] {
        let t = json!({"recipe": {"parts": [{"shape": s}]}});
        assert!(make(&t, json!({})).is_err(), "{s} was allowed");
    }
}
