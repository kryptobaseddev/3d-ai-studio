//! Prices, and the words for a shop. These give answers, not models. Twin of `tools/sell.py`.

use crate::{
    P, Said,
    areas::{Grid, subject},
    photo::{Mix, Photo},
    short,
};
use serde_json::{Value, json};

/// Two decimals and commas: "1,234.50".
fn money(v: f64) -> String {
    let s = format!("{v:.2}");
    let (whole, part) = s.split_once('.').unwrap_or((&s, "00"));
    format!("{}.{part}", commas(whole))
}

/// A comma for every thousand in a whole number.
fn commas(s: &str) -> String {
    let (sign, digits) = s.strip_prefix('-').map_or(("", s), |d| ("-", d));
    let mut out = String::from(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn round(v: f64, n: usize) -> f64 {
    format!("{v:.n$}").parse().unwrap_or(v)
}

fn line(label: impl Into<String>, value: impl Into<String>) -> Value {
    json!({"label": label.into(), "value": value.into()})
}

fn main_line(label: impl Into<String>, value: impl Into<String>) -> Value {
    json!({"label": label.into(), "value": value.into(), "main": true})
}

pub fn print_cost(p: &P) -> Said<Value> {
    let parts = [
        (
            "Filament",
            p.n("grams") / 1000.0 * p.n("spool_price") * (1.0 + p.n("waste") / 100.0),
        ),
        ("Electricity", p.n("hours") * p.n("watts") / 1000.0 * p.n("power_price")),
        (
            "Printer wear",
            p.n("hours") * p.n("printer_price") / p.n("printer_life"),
        ),
        ("Your time", p.n("minutes") / 60.0 * p.n("wage")),
        ("Packaging and extras", p.n("extras")),
    ];
    let total: f64 = parts.iter().map(|(_, v)| v).sum();
    let price = total / (1.0 - p.n("margin") / 100.0);
    let m = |v: f64| format!("{}{}", p.s("currency"), money(v));
    let mut result: Vec<Value> = parts.iter().map(|(k, v)| line(*k, m(*v))).collect();
    result.push(main_line("Cost", m(total)));
    result.push(main_line(
        format!("Price for {}% profit", short(p.n("margin"))),
        m(price),
    ));
    Ok(json!({
        "result": result,
        "numbers": {"cost": round(total, 2), "price": round(price, 2)},
        "notes": ["Shop fees and shipping are not included. The Shop profit tool adds them."],
    }))
}

pub fn shop_profit(p: &P) -> Said<Value> {
    let m = |v: f64| {
        format!(
            "{}{}{}",
            if v < 0.0 { "-" } else { "" },
            p.s("currency"),
            money(v.abs())
        )
    };
    let rate = (p.n("sale_fee") + p.n("pay_fee") + p.n("ads")) / 100.0;
    let fixed = p.n("listing_fee") + p.n("pay_fixed");
    let gross = p.n("price") + p.n("shipping_paid");
    let fees = gross * rate + fixed;
    let keep = gross - fees - p.n("cost") - p.n("shipping_cost");
    let base = fixed + p.n("cost") + p.n("shipping_cost") - p.n("shipping_paid") * (1.0 - rate);
    let even = (rate < 1.0).then(|| (base / (1.0 - rate)).max(0.0));
    let left = 1.0 - rate - p.n("target") / 100.0;
    let want = (left > 0.0).then(|| (base / left).max(0.0));
    Ok(json!({
        "result": [
            line("Buyer pays", m(gross)),
            line("Fees", m(fees)),
            line("Making and posting it", m(p.n("cost") + p.n("shipping_cost"))),
            main_line("You keep", m(keep)),
            line("Break-even price", even.map_or_else(|| "none".into(), m)),
            main_line(
                format!("Price for {}% profit", short(p.n("target"))),
                want.map_or_else(|| "not possible with these fees".into(), m),
            ),
        ],
        "numbers": {"keep": round(keep, 2), "fees": round(fees, 2), "price_for_target": want.map(|v| round(v, 2))},
        "notes": [
            "The fees start at Etsy's usual US rates. Check your own shop's rates, because they change and differ by country.",
            "Tax is not included.",
        ],
    }))
}

pub fn sales_plan(p: &P) -> Said<Value> {
    let month = (p.n("goal") / p.n("profit_each")).ceil();
    let week = month / 4.345;
    let runs = p.n("run_hours");
    let room = p.n("printers") * runs * 7.0 / p.n("hours");
    let work = week * p.n("minutes") / 60.0;
    let whole = |v: f64| commas(&format!("{v:.0}"));
    let steps = [
        format!(
            "Print {:.0} items this week, about {:.0} a day with one day off.",
            week.ceil(),
            (week / 6.0).ceil()
        ),
        format!("Set aside {work:.1} hours for finishing and packing."),
        format!(
            "Aim for about {} visitors a week. New photos and one new listing a week help most.",
            whole((week / (p.n("visit_rate") / 100.0)).ceil())
        ),
        "On Sunday, compare what sold with this plan and change one thing.".into(),
    ];
    let mut notes = vec![];
    if room < week {
        notes.push(format!(
            "Your printers can make about {:.0} a week, which is not enough. You would need {:.0} printers, a faster print or a higher price.",
            room.trunc(),
            (week * p.n("hours") / (runs * 7.0)).ceil()
        ));
    }
    Ok(json!({
        "result": [
            main_line("Items a month", whole(month)),
            main_line("Items a week", whole(week.ceil())),
            line("Printers busy", format!("{:.0}%", (week / room).min(9.99) * 100.0)),
            line("Your hours a week", format!("{work:.1}")),
        ],
        "steps": steps,
        "numbers": {"per_month": month as i64, "per_week": round(week, 1), "capacity_per_week": round(room, 1)},
        "notes": notes,
    }))
}

/// With a capital first letter.
fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

pub fn listing_text(p: &P) -> Said<Value> {
    let split = |k: &str| -> Vec<&str> {
        p.s(k)
            .split([',', ';', '|'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect()
    };
    let (who, good) = (split("who"), split("features"));
    let item = cap(p.s("item").trim());
    let plain: String = p
        .s("item")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || "_'-".contains(*c))
        .collect();
    let base: Vec<&str> = plain.split_whitespace().collect();
    let Some(last) = base.last() else {
        return Err("say what it is in a few words".into());
    };
    let long = |s: &str| s.chars().count();
    let mut title = item.clone();
    for more in who
        .iter()
        .map(|w| format!("Gift for {}", cap(w)))
        .chain(good.iter().map(|f| cap(f)))
    {
        if long(&title) + long(&more) + 2 <= 140 {
            title = format!("{title}, {more}");
        }
    }
    let mut pool = vec![base.join(" "), base[base.len().saturating_sub(2)..].join(" ")];
    pool.extend(who.iter().map(|w| format!("{w} gift")));
    pool.extend(who.iter().map(|w| format!("gift for {w}")));
    pool.extend(good.iter().map(ToString::to_string));
    pool.extend([
        format!("3d printed {last}"),
        format!("custom {last}"),
        format!("{last} gift"),
    ]);
    pool.extend(["3d printed gift", "small gift idea", "made to order"].map(String::from));
    let mut tags: Vec<String> = vec![];
    for t in pool {
        let t = t.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
        if (3..=20).contains(&long(&t)) && !tags.contains(&t) {
            tags.push(t);
        }
    }
    tags.truncate(13);
    let mut text = vec![format!("{item}, 3D printed to order.")];
    if !good.is_empty() {
        let all: Vec<String> = good.iter().map(|f| format!("- {}", cap(f))).collect();
        text.push(format!("Why you'll like it:\n{}", all.join("\n")));
    }
    match who.as_slice() {
        [] => {}
        [one] => text.push(format!("A good gift for {one}.")),
        [all @ .., last] => text.push(format!("A good gift for {} and {last}.", all.join(", "))),
    }
    let facts: Vec<String> = [("Size", "size"), ("Material", "material")]
        .iter()
        .filter(|(_, k)| !p.s(k).is_empty())
        .map(|(label, k)| format!("{label}: {}", p.s(k)))
        .collect();
    if !facts.is_empty() {
        text.push(facts.join("\n"));
    }
    text.push("Fine layer lines are a normal part of 3D printing. Keep it out of hot cars and direct sun.".into());
    Ok(json!({
        "result": [
            line("Title", title.clone()),
            line("Tags", tags.join(", ")),
            line("Description", text.join("\n\n")),
        ],
        "numbers": {"title_length": long(&title), "tags": tags},
        "notes": [
            "Say in the listing if you did not design the model yourself, and check that its license allows selling prints.",
            "Ask the assistant to rewrite this in your own voice.",
        ],
    }))
}

/// Tones stretched until half a percent of the dots is black and half a percent white.
fn stretched(im: &mut Photo) {
    let mut many = [0u64; 256];
    im.light().iter().for_each(|v| many[*v as usize] += 1);
    let cut = (im.dots.len() as f64 * 0.5 / 100.0).floor() as u64;
    let drop = |many: &mut [u64; 256], order: &mut dyn Iterator<Item = usize>| {
        let mut left = cut;
        for i in order {
            let gone = left.min(many[i]);
            many[i] -= gone;
            left -= gone;
            if left == 0 {
                break;
            }
        }
    };
    drop(&mut many, &mut (0..256));
    drop(&mut many, &mut (0..256).rev());
    let lo = many.iter().position(|n| *n > 0).unwrap_or(255) as f64;
    let hi = many.iter().rposition(|n| *n > 0).unwrap_or(0) as f64;
    if hi > lo {
        let scale = 255.0 / (hi - lo);
        im.each(|v| (f64::from(v) * scale + -lo * scale).clamp(0.0, 255.0) as u8);
    }
}

/// What there is to say about it, and the picture as a JPEG file.
pub fn listing_photo(p: &P) -> Said<(Value, Vec<u8>)> {
    let mut im = Photo::open(p.s("image"), 3000)?;
    im.dots.iter_mut().for_each(|d| d[3] = 255);
    stretched(&mut im);
    let bright = (p.n("brightness") / 100.0) as f32;
    im.each(|v| (bright * f32::from(v)).clamp(0.0, 255.0) as u8);
    let n = p.whole("pixels");
    let long = im.wide.max(im.high) as f64;
    let whole = |im: &Photo| [0.0, 0.0, im.wide as f64, im.high as f64];
    let out = if p.s("background") == "plain" {
        let small = Photo::open(p.s("image"), 700)?;
        let on = subject(&small)?;
        let mask = Photo {
            wide: on.wide,
            high: on.high,
            dots: on.v.iter().map(|on| [if *on { 255 } else { 0 }; 4]).collect(),
        };
        let mask = mask
            .resized(im.wide, im.high, whole(&mask), Mix::Cubic)
            .soft(long / 700.0);
        let inside = Grid::of(&mask, |d| d[0] > 128);
        if !inside.v.contains(&true) {
            return Err("nothing in that picture stands out; keep its background".into());
        }
        let [x0, y0, x1, y1] = inside.bounds();
        let (im, mask) = (im.cut([x0, y0, x1, y1]), mask.cut([x0, y0, x1, y1]));
        let k = n as f64 * (1.0 - 2.0 * p.n("space") / 100.0) / im.wide.max(im.high) as f64;
        let [w, h] = [im.wide, im.high].map(|v| (v as f64 * k).round_ties_even().max(1.0) as usize);
        let (im, mask) = (
            im.resized(w, h, whole(&im), Mix::Lanczos),
            mask.resized(w, h, whole(&mask), Mix::Lanczos),
        );
        let color = u32::from_str_radix(p.s("background_color").trim_start_matches('#'), 16).unwrap_or(0xff_ffff);
        let [_, r, g, b] = color.to_be_bytes();
        let mut out = Photo::plain(n, n, [r, g, b, 255]);
        let at = [(n - w) / 2, (n - h) / 2];
        let mut shade = Photo::plain(n, n, [0; 4]);
        let mut dim = mask.clone();
        dim.each(|v| (u32::from(v) * 70 / 255) as u8);
        shade.lay(&dim, &Photo::plain(w, h, [255; 4]), [at[0] + n / 120, at[1] + n / 70]);
        out.lay(
            &Photo::plain(n, n, [0, 0, 0, 255]),
            &shade.soft(n as f64 / 70.0),
            [0, 0],
        );
        out.lay(&im, &mask, at);
        out
    } else {
        // the biggest square from the middle
        let (w, h) = (im.wide as f64, im.high as f64);
        let side = w.min(h);
        let (x, y) = ((w - side) * 0.5, (h - side) * 0.5);
        im.resized(n, n, [x, y, x + side, y + side], Mix::Lanczos)
    };
    let said = json!({
        "result": [{"label": "Size", "value": format!("{n} x {n} pixels")}],
        "notes": ["Buyers should see the real thing, so check that the colors still match your print."],
    });
    Ok((said, out.sharper(2.0, 60, 3).jpeg(93)?))
}
