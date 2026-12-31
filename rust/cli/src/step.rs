//! A shape as a STEP file, which CAD programs open as a solid. Every triangle becomes a flat face. Twin of harness/studio3d/step.py.

use std::{collections::HashMap, fmt::Write as _};
use studio3d_ready::{
    hull::{cross, dot},
    solid::Solid,
};

type V = [f64; 3];

struct File {
    text: String,
    lines: usize,
}

impl File {
    fn add(&mut self, body: &str) -> usize {
        self.lines += 1;
        let _ = writeln!(self.text, "#{} = {body};", self.lines); // writing to a String can't fail
        self.lines
    }

    fn point(&mut self, p: &V) -> usize {
        self.add(&format!("CARTESIAN_POINT('',{})", three(p)))
    }

    fn toward(&mut self, v: &V) -> usize {
        self.add(&format!("DIRECTION('',{})", three(&unit(v))))
    }
}

fn number(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0');
    if s == "-0." { "0.".into() } else { s.into() }
}

fn three(p: &V) -> String {
    format!("({})", p.map(number).join(","))
}

fn unit(v: &V) -> V {
    let long = dot(v, v).sqrt();
    if long > 0.0 { v.map(|x| x / long) } else { *v }
}

fn less(a: &V, b: &V) -> V {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn ids(all: &[usize]) -> String {
    let all: Vec<String> = all.iter().map(|i| format!("#{i}")).collect();
    all.join(",")
}

pub fn write(s: &Solid, name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '\'' && c != '\\' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut f = File {
        text: String::new(),
        lines: 0,
    };
    let app = f.add("APPLICATION_CONTEXT('automotive design')");
    f.add(&format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2010,#{app})"
    ));
    let about = f.add(&format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let part = f.add(&format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
    ));
    let product = f.add(&format!("PRODUCT('{name}','{name}','',(#{about}))"));
    let form = f.add(&format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let made = f.add(&format!("PRODUCT_DEFINITION('design','',#{form},#{part})"));
    let shape = f.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{made})"));
    let mm = f.add("( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )");
    let angle = f.add("( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )");
    let solid = f.add("( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )");
    let near = f.add(&format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-06),#{mm},'distance_accuracy_value','confusion accuracy')"
    ));
    let space = f.add(&format!(
        "( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{near})) \
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{angle},#{solid})) REPRESENTATION_CONTEXT('Context','3D') )"
    ));
    let at = f.point(&[0.0; 3]);
    let up = f.toward(&[0.0, 0.0, 1.0]);
    let right = f.toward(&[1.0, 0.0, 0.0]);
    let origin = f.add(&format!("AXIS2_PLACEMENT_3D('',#{at},#{up},#{right})"));

    let points: Vec<usize> = s.points.iter().map(|p| f.point(p)).collect();
    let corners: Vec<usize> = points
        .iter()
        .map(|p| f.add(&format!("VERTEX_POINT('',#{p})")))
        .collect();
    let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
    let mut faces = vec![];
    for t in &s.faces {
        let [i, j, k] = t.map(|i| i as usize);
        let (a, b, c) = (&s.points[i], &s.points[j], &s.points[k]);
        let mut around = vec![];
        for (from, to) in [(i, j), (j, k), (k, i)] {
            let (lo, hi) = (from.min(to), from.max(to));
            let edge = if let Some(e) = edges.get(&(lo, hi)) {
                *e
            } else {
                let along = less(&s.points[hi], &s.points[lo]);
                let d = f.toward(&along);
                let v = f.add(&format!("VECTOR('',#{d},{})", number(dot(&along, &along).sqrt())));
                let line = f.add(&format!("LINE('',#{},#{v})", points[lo]));
                let e = f.add(&format!("EDGE_CURVE('',#{},#{},#{line},.T.)", corners[lo], corners[hi]));
                edges.insert((lo, hi), e);
                e
            };
            let way = if from < to { ".T." } else { ".F." };
            around.push(f.add(&format!("ORIENTED_EDGE('',*,*,#{edge},{way})")));
        }
        let ring = f.add(&format!("EDGE_LOOP('',({}))", ids(&around)));
        let bound = f.add(&format!("FACE_OUTER_BOUND('',#{ring},.T.)"));
        let side = less(b, a);
        let out = f.toward(&cross(&side, &less(c, a)));
        let along = f.toward(&side);
        let axes = f.add(&format!("AXIS2_PLACEMENT_3D('',#{},#{out},#{along})", points[i]));
        let plane = f.add(&format!("PLANE('',#{axes})"));
        faces.push(f.add(&format!("ADVANCED_FACE('',(#{bound}),#{plane},.T.)")));
    }
    let shell = f.add(&format!("CLOSED_SHELL('',({}))", ids(&faces)));
    let body = f.add(&format!("MANIFOLD_SOLID_BREP('{name}',#{shell})"));
    let whole = f.add(&format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('{name}',(#{origin},#{body}),#{space})"
    ));
    f.add(&format!("SHAPE_DEFINITION_REPRESENTATION(#{shape},#{whole})"));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('faceted STEP, made from a mesh'),'2;1');\n\
         FILE_NAME('{name}.step','',(''),(''),'studio3d','studio3d','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        f.text
    )
}
