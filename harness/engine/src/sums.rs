//! Small sums in a recipe, such as "width + 2 * wall". Read by hand, never run: the same words as recipe.py allows.
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(f64),
    Text(String),
    Bool(bool),
}
pub type Names = HashMap<String, Val>;
type R<T> = Result<T, String>;

impl Val {
    pub fn num(&self) -> R<f64> {
        match self {
            Val::Num(x) => Ok(*x),
            Val::Bool(b) => Ok(*b as u8 as f64),
            Val::Text(t) => Err(format!("a sum uses the words {t:?} as a number")),
        }
    }
    pub fn yes(&self) -> bool {
        match self {
            Val::Num(x) => *x != 0.0,
            Val::Bool(b) => *b,
            Val::Text(t) => !t.is_empty(),
        }
    }
    pub fn show(&self) -> String {
        match self {
            Val::Text(t) => t.clone(),
            Val::Bool(b) => if *b { "True" } else { "False" }.into(),
            // like Python's "g": six significant digits
            Val::Num(x) if *x == 0.0 => "0".into(),
            Val::Num(x) => {
                let digits = (5 - x.abs().log10().floor() as i32).clamp(0, 12) as usize;
                let s = format!("{x:.digits$}");
                if s.contains('.') {
                    s.trim_end_matches('0').trim_end_matches('.').into()
                } else {
                    s
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Text(String),
    Word(String),
    Sign(&'static str),
}

const SIGNS: [&str; 14] = [
    "<=", ">=", "==", "!=", "+", "-", "*", "/", "%", "<", ">", "(", ")", ",",
];

fn cut_up(s: &str) -> R<Vec<Tok>> {
    let (c, mut i, mut out) = (s.chars().collect::<Vec<_>>(), 0, vec![]);
    while i < c.len() {
        let start = i;
        if c[i].is_whitespace() {
            i += 1;
        } else if c[i].is_ascii_digit() || c[i] == '.' {
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            let t: String = c[start..i].iter().collect();
            out.push(Tok::Num(
                t.parse().map_err(|_| format!("{t:?} is not a number"))?,
            ));
        } else if c[i].is_ascii_alphabetic() || c[i] == '_' {
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Word(c[start..i].iter().collect()));
        } else if c[i] == '\'' || c[i] == '"' {
            i += 1;
            while i < c.len() && c[i] != c[start] {
                i += 1;
            }
            if i == c.len() {
                return Err(format!("words without an end in {s:?}"));
            }
            out.push(Tok::Text(c[start + 1..i].iter().collect()));
            i += 1;
        } else {
            let rest: String = c[i..(i + 2).min(c.len())].iter().collect();
            let sign = SIGNS
                .iter()
                .find(|x| rest.starts_with(**x))
                .ok_or(format!("a template can't use this in a sum: {s:?}"))?;
            out.push(Tok::Sign(sign));
            i += sign.len();
        }
    }
    Ok(out)
}

struct Reader<'a> {
    toks: Vec<Tok>,
    at: usize,
    depth: usize,
    names: &'a Names,
    /// False while passing over the side of an "if" that is not taken.
    live: bool,
}

pub fn work_out(text: &str, names: &Names) -> R<Val> {
    if text.len() > 200 {
        return Err("a sum in this template is too long".into());
    }
    let mut r = Reader {
        toks: cut_up(text)?,
        at: 0,
        depth: 0,
        names,
        live: true,
    };
    let v = r.choice()?;
    if r.at < r.toks.len() {
        return Err(format!(
            "this template has a sum that makes no sense: {text:?}"
        ));
    }
    match v {
        Val::Num(x) if !x.is_finite() => Err(format!(
            "these settings break a sum in this template: {text:?}"
        )),
        v => Ok(v),
    }
}

impl Reader<'_> {
    fn sign(&mut self, any: &[&'static str]) -> Option<&'static str> {
        let Some(Tok::Sign(s)) = self.toks.get(self.at) else {
            return None;
        };
        let s = any.contains(s).then_some(*s)?;
        self.at += 1;
        Some(s)
    }
    fn word(&mut self, w: &str) -> bool {
        let yes = matches!(self.toks.get(self.at), Some(Tok::Word(x)) if x == w);
        self.at += yes as usize;
        yes
    }
    fn need(&mut self, s: &'static str) -> R<()> {
        self.sign(&[s])
            .map(|_| ())
            .ok_or(format!("a sum is missing {s:?}"))
    }
    /// a if test else b. The test comes second, so the first side is passed over once to find it.
    fn choice(&mut self) -> R<Val> {
        self.depth += 1;
        if self.depth > 24 {
            return Err("a sum in this template is nested too deeply".into());
        }
        let (start, live) = (self.at, self.live);
        if !live {
            // already passing over: once is enough, or nesting would cost twice as much at every level
            self.either()?;
            if self.word("if") {
                self.either()?;
                if !self.word("else") {
                    return Err("a sum has an if without an else".into());
                }
                self.choice()?;
            }
            self.depth -= 1;
            return Ok(Val::Num(0.0));
        }
        self.live = false;
        self.either()?;
        let end = self.at;
        self.live = live;
        let v = if self.word("if") {
            let test = self.either()?.yes();
            if !self.word("else") {
                return Err("a sum has an if without an else".into());
            }
            self.live = !test;
            let other = self.choice()?;
            let after = self.at;
            self.live = test;
            self.at = start;
            let first = self.either()?;
            self.at = after;
            if test { first } else { other }
        } else {
            self.at = start;
            let v = self.either()?;
            debug_assert_eq!(self.at, end);
            v
        };
        self.live = live;
        self.depth -= 1;
        Ok(v)
    }
    fn either(&mut self) -> R<Val> {
        let mut v = self.both()?;
        while self.word("or") {
            let w = self.both()?;
            v = Val::Bool(v.yes() || w.yes());
        }
        Ok(v)
    }
    fn both(&mut self) -> R<Val> {
        let mut v = self.not()?;
        while self.word("and") {
            let w = self.not()?;
            v = Val::Bool(v.yes() && w.yes());
        }
        Ok(v)
    }
    fn not(&mut self) -> R<Val> {
        if self.word("not") {
            Ok(Val::Bool(!self.not()?.yes()))
        } else {
            self.compare()
        }
    }
    fn compare(&mut self) -> R<Val> {
        let a = self.add()?;
        let Some(s) = self.sign(&["<=", ">=", "==", "!=", "<", ">"]) else {
            return Ok(a);
        };
        let b = self.add()?;
        if !self.live {
            return Ok(Val::Bool(false));
        }
        let same = match (&a, &b) {
            (Val::Text(x), Val::Text(y)) => x == y,
            (Val::Text(_), _) | (_, Val::Text(_)) => false,
            _ => a.num()? == b.num()?,
        };
        Ok(Val::Bool(match s {
            "==" => same,
            "!=" => !same,
            "<" => a.num()? < b.num()?,
            ">" => a.num()? > b.num()?,
            "<=" => a.num()? <= b.num()?,
            _ => a.num()? >= b.num()?,
        }))
    }
    fn two(&self, a: Val, b: Val, f: impl Fn(f64, f64) -> f64) -> R<Val> {
        if self.live {
            Ok(Val::Num(f(a.num()?, b.num()?)))
        } else {
            Ok(Val::Num(0.0))
        }
    }
    fn add(&mut self) -> R<Val> {
        let mut a = self.times()?;
        while let Some(s) = self.sign(&["+", "-"]) {
            let b = self.times()?;
            a = self.two(a, b, |x, y| if s == "+" { x + y } else { x - y })?;
        }
        Ok(a)
    }
    fn times(&mut self) -> R<Val> {
        let mut a = self.minus()?;
        while let Some(s) = self.sign(&["*", "/", "%"]) {
            let b = self.minus()?;
            a = self.two(a, b, |x, y| match s {
                "*" => x * y,
                "/" => x / y,
                _ => x - y * (x / y).floor(),
            })?;
        }
        Ok(a)
    }
    fn minus(&mut self) -> R<Val> {
        match self.sign(&["+", "-"]) {
            Some(s) => {
                self.depth += 1;
                if self.depth > 24 {
                    return Err("a sum in this template is nested too deeply".into());
                }
                let v = self.minus()?;
                self.depth -= 1;
                self.two(Val::Num(0.0), v, |_, x| if s == "-" { -x } else { x })
            }
            None => self.one(),
        }
    }
    fn one(&mut self) -> R<Val> {
        let t = self
            .toks
            .get(self.at)
            .cloned()
            .ok_or("a sum stops too early")?;
        self.at += 1;
        match t {
            Tok::Num(x) => Ok(Val::Num(x)),
            Tok::Text(s) => Ok(Val::Text(s)),
            Tok::Sign("(") => {
                let v = self.choice()?;
                self.need(")")?;
                Ok(v)
            }
            Tok::Word(w) if self.sign(&["("]).is_some() => {
                let mut a = vec![self.choice()?];
                while self.sign(&[","]).is_some() {
                    a.push(self.choice()?);
                }
                self.need(")")?;
                if self.live {
                    call(&w, &a)
                } else {
                    Ok(Val::Num(0.0))
                }
            }
            Tok::Word(w) if w == "True" || w == "False" => Ok(Val::Bool(w == "True")),
            Tok::Word(w) => self.names.get(&w).cloned().ok_or(format!(
                "this template uses {w:?}, which is not one of its settings"
            )),
            Tok::Sign(s) => Err(format!("a sum has {s:?} where a number should be")),
        }
    }
}

fn call(name: &str, args: &[Val]) -> R<Val> {
    let a = args.iter().map(Val::num).collect::<R<Vec<_>>>()?;
    Ok(Val::Num(match (name, a.as_slice()) {
        ("min", _) => a.iter().copied().fold(f64::INFINITY, f64::min),
        ("max", _) => a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        ("abs", [x]) => x.abs(),
        ("round", [x]) => x.round_ties_even(),
        ("floor", [x]) => x.floor(),
        ("ceil", [x]) => x.ceil(),
        ("sqrt", [x]) => x.sqrt(),
        ("sin", [x]) => x.to_radians().sin(),
        ("cos", [x]) => x.to_radians().cos(),
        ("tan", [x]) => x.to_radians().tan(),
        _ => return Err(format!("a template can't use {name:?} in a sum")),
    }))
}

/// Words with {setting} in them.
pub fn fill_in(text: &str, names: &Names) -> R<String> {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once('{') {
        let (name, tail) = after
            .split_once('}')
            .ok_or("a { has no } in this template")?;
        out += before;
        out += &names
            .get(name)
            .ok_or(format!(
                "this template uses {name:?}, which is not one of its settings"
            ))?
            .show();
        rest = tail;
    }
    Ok((out + rest).chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_match_python() {
        let mut n = Names::new();
        n.insert("a".into(), Val::Num(7.0));
        n.insert("closed".into(), Val::Bool(true));
        n.insert("leg".into(), Val::Text("round".into()));
        for (s, want) in [
            ("a + 2 * 3", 13.0),
            ("-a % 4", 1.0),
            ("(a*3.4+1) if closed else (1/0)", 24.8),
            ("1 if leg=='square' else 2", 2.0),
            ("min(200, max(40, a*5))", 40.0),
            ("round(2.5)", 2.0),
            ("sin(90)", 1.0),
            ("not closed or a > 6", 1.0),
            ("2 - -3 - 1", 4.0),
        ] {
            let got = work_out(s, &n).unwrap().num().unwrap();
            assert!((got - want).abs() < 1e-9, "{s}: {got}");
        }
        for bad in [
            "__import__('os')",
            "a.b",
            "a**2",
            "open('x')",
            "1/0",
            "nope",
            "a if closed",
            "(1",
            "'x'+1",
            "",
        ] {
            assert!(work_out(bad, &n).is_err(), "{bad} was allowed");
        }
        assert!(work_out(&"(".repeat(199), &n).is_err());
        assert_eq!(fill_in("{a} mm, {leg}", &n).unwrap(), "7 mm, round");
    }
}
