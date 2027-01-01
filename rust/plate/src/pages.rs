//! Several plates that belong together: one thing to make, printed one plate after another. Each is a plate of its own.

use crate::{
    add::arrange,
    paint::ONE,
    place,
    store::{Desk, GAP, MOST, MOST_COLORS, Object, Plate, new_id},
};
use serde_json::{Value, json};
use std::collections::HashSet;
use studio3d_job::slugify;
use studio3d_spools::{
    Fail, Res, no,
    py::{or_text, round},
};

const MOST_PLATES: usize = 30;

/// Another empty plate for the same thing, with the same colors.
pub fn fresh(p: &mut Plate, last: i64) -> Plate {
    let (project, first) = (
        p.project.get_or_insert_with(|| p.id.clone()).clone(),
        *p.page.get_or_insert(1),
    );
    let page = last.max(first) + 1;
    let base = p
        .name
        .rsplit_once(", plate ")
        .map_or(p.name.as_str(), |(n, _)| n)
        .to_string();
    let short: String = slugify(&base).chars().take(50).collect();
    Plate {
        id: format!("{short}-{}", &new_id()[..6]),
        name: format!("{base}, plate {page}"),
        printer: p.printer.clone(),
        colors: p.colors.clone(),
        objects: vec![],
        job: None,
        from: None,
        rev: 0,
        changed: 0.0,
        project: Some(project),
        page: Some(page),
    }
}

/// The others that change along with a plate, saved with it or not at all.
pub struct Others(pub Vec<Plate>);

impl Others {
    /// The plates of its project: [id, number], in order, itself among them.
    fn all(&self, desk: &Desk, p: &Plate) -> Vec<(String, i64)> {
        let mut all = desk.pages(p);
        all.extend(
            self.0
                .iter()
                .filter(|o| all.iter().all(|a| a.0 != o.id))
                .map(|o| (o.id.clone(), o.page.unwrap_or(1)))
                .collect::<Vec<_>>(),
        );
        all.sort_by_key(|a| a.1);
        all
    }

    pub fn new_one(&mut self, desk: &Desk, p: &mut Plate) -> Res<&mut Plate> {
        let all = self.all(desk, p);
        if all.len() >= MOST_PLATES {
            return no(format!("there can be {MOST_PLATES} plates together"));
        }
        self.0.push(fresh(p, all.last().map_or(1, |a| a.1)));
        self.0.last_mut().ok_or_else(|| Fail::Broken("no plate".into()))
    }

    fn find(&mut self, desk: &Desk, p: &mut Plate, to: &Value) -> Res<&mut Plate> {
        if to == "new" {
            return self.new_one(desk, p);
        }
        let all = self.all(desk, p);
        let id = all
            .iter()
            .find(|a| to.as_i64() == Some(a.1) || to.as_str() == Some(&a.0))
            .map(|a| a.0.clone());
        let Some(id) = id.filter(|id| *id != p.id) else {
            let there: Vec<String> = all.iter().filter(|a| a.0 != p.id).map(|a| a.1.to_string()).collect();
            return no(format!(
                "`to` is \"new\" or the number of another plate that belongs to this one{}",
                match there.len() {
                    0 => String::new(),
                    _ => format!(": {}", there.join(", ")),
                }
            ));
        };
        let at = match self.0.iter().position(|o| o.id == id) {
            Some(i) => i,
            None => {
                self.0.push(desk.load(&id)?);
                self.0.len() - 1
            }
        };
        Ok(&mut self.0[at])
    }

    /// Moves these to another plate, in the same colors.
    pub fn send(&mut self, desk: &Desk, p: &mut Plate, ids: &HashSet<String>, to: &Value) -> Res<()> {
        let there = self.find(desk, p, to)?;
        let (go, stay): (Vec<Object>, Vec<Object>) = p.objects.drain(..).partition(|o| ids.contains(&o.id));
        p.objects = stay;
        put_on(desk, p, there, go)
    }

    /// What finds no place goes to more plates.
    pub fn spill(&mut self, desk: &Desk, p: &mut Plate, mut lost: HashSet<String>, gap: f64) -> Res<()> {
        while !lost.is_empty() {
            let (go, stay): (Vec<Object>, Vec<Object>) = p.objects.drain(..).partition(|o| lost.contains(&o.id));
            p.objects = stay;
            let there = self.new_one(desk, p)?;
            there.objects = go;
            let left = arrange(desk, there, &lost, gap)?;
            if left.len() == lost.len() {
                return no("something is too big for this plate");
            }
            let (more, stay) = there.objects.drain(..).partition(|o| left.contains(&o.id));
            there.objects = stay;
            p.objects.extend::<Vec<Object>>(more);
            lost = left;
        }
        Ok(())
    }
}

fn put_on(desk: &Desk, from: &Plate, there: &mut Plate, mut go: Vec<Object>) -> Res<()> {
    if there.objects.len() + go.len() > MOST {
        return no(format!("a plate can hold {MOST} objects"));
    }
    // the number each color has over there
    let mut used = HashSet::new();
    for q in go.iter().flat_map(|o| &o.parts) {
        used.insert(q.color);
        if q.paint.is_some() {
            let b = desk.mesh(q)?.painter(ONE, &desk.paint(q)?)?;
            used.extend(
                b.areas()
                    .iter()
                    .enumerate()
                    .skip(1)
                    .filter(|(_, a)| **a > 0.0)
                    .map(|(n, _)| n),
            );
        }
    }
    let mut to: Vec<u8> = (0..=from.colors.len() as u8).collect();
    for (i, c) in from.colors.iter().enumerate().filter(|(i, _)| used.contains(&(i + 1))) {
        let same = |x: &crate::store::Color| x.color == c.color && x.slot == c.slot && x.material == c.material;
        let at = there.colors.iter().position(same).unwrap_or_else(|| {
            there.colors.push(c.clone());
            there.colors.len() - 1
        });
        to[i + 1] = at as u8 + 1;
    }
    if there.colors.len() > MOST_COLORS {
        return no(format!("a plate can have {MOST_COLORS} colors"));
    }
    if to.iter().enumerate().any(|(i, n)| i != *n as usize) {
        for q in go.iter_mut().flat_map(|o| &mut o.parts) {
            if q.paint.is_some() {
                let mut b = desk.mesh(q)?.painter(ONE, &desk.paint(q)?)?;
                b.swap(&to);
                q.paint = desk.keep_paint(&b.save())?;
            }
            q.color = to[q.color] as usize;
        }
    }
    let ids = go.iter().map(|o| o.id.clone()).collect();
    there.objects.extend(go);
    if !desk.clashes(there)?.is_empty() && !arrange(desk, there, &ids, GAP)?.is_empty() {
        return no(format!("that doesn't fit on {}", there.name));
    }
    Ok(())
}

/// A file with several plates: each gets one of its own. `which` has the plate of each object.
pub fn apart(desk: &Desk, p: &mut Plate, which: &[usize]) -> Res<Vec<Plate>> {
    let mut all: Vec<usize> = which.to_vec();
    all.sort_unstable();
    all.dedup();
    let mut others = vec![];
    if all.len() < 2 || all.len() > MOST_PLATES || which.len() != p.objects.len() {
        return Ok(others);
    }
    let objects: Vec<Object> = std::mem::take(&mut p.objects);
    let mut each: Vec<Vec<Object>> = all.iter().map(|_| vec![]).collect();
    for (o, w) in objects.into_iter().zip(which) {
        each[all.iter().position(|a| a == w).unwrap_or(0)].push(o);
    }
    for (i, objects) in each.into_iter().enumerate() {
        let mut new = (i > 0).then(|| fresh(p, i as i64));
        let there = new.as_mut().unwrap_or(p);
        there.objects = objects;
        middle(desk, there)?;
        others.extend(new);
    }
    Ok(others)
}

fn middle(desk: &Desk, p: &mut Plate) -> Res<()> {
    let mut ends = place::ends([]);
    for o in &p.objects {
        ends = place::over(ends, desk.around(o)?);
    }
    let (bed, mid) = (p.printer.flat(), place::middle(&ends));
    for o in &mut p.objects {
        o.at = [0, 1].map(|k| round(o.at[k] + (bed[k] / 2.0 - mid[k]), 3));
    }
    if !desk.clashes(p)?.is_empty() {
        let ids = p.objects.iter().map(|o| o.id.clone()).collect();
        arrange(desk, p, &ids, GAP)?;
    }
    Ok(())
}

/// The plate as the page and agents get it, with the others that belong to it.
pub fn told(desk: &Desk, p: &Plate, mut said: Value) -> Value {
    if p.project.is_some() {
        let one = |(id, n): (String, i64)| {
            let d = desk.load(&id).ok();
            json!({"id": id, "number": n, "models": d.as_ref().map_or(0, |d| d.objects.len()), "job": d.and_then(|d| d.job).filter(|j| desk.out.join(or_text(&json!(j))).is_dir())})
        };
        said["plates"] = desk.pages(p).into_iter().map(one).collect();
    }
    said
}
