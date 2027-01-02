//! Hinges, snaps and latches, tested before they are printed (rust/joints, docs/JOINTS.md). The chat has the same three for its model.

use super::word;
use crate::agents::{Call, Out};
use studio3d_chat::shape;
use studio3d_joints as joints;
use studio3d_ready::solid::Solid;
use studio3d_spools::{Fail, Res, no, py::Obj};

fn model(c: &Call, a: &Obj) -> Res<Solid> {
    let (file, project) = (word(a, "file", ""), word(a, "project", ""));
    let path = match (file.is_empty(), project.is_empty()) {
        (false, true) => c.file(&file)?,
        (true, false) => super::maker::project_model(c, &project)?.0,
        _ => return no("give a file or a project"),
    };
    shape::load(&path)
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let said = match name {
        "joint_test" => joints::sizes(a).map_err(Fail::Value),
        "swing_test" => model(c, a).and_then(|still| {
            let other = match word(a, "moving_file", "").as_str() {
                "" => None,
                f => Some(shape::load(&c.file(f)?)?),
            };
            joints::swing_in(&still, other.as_ref(), a).map_err(Fail::Value)
        }),
        "bend_test" => model(c, a).and_then(|s| joints::bend(&s, a).map_err(Fail::Value)),
        _ => return None,
    };
    Some(said.map(Into::into))
}
