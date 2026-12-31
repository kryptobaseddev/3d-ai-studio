"""Working out prices and getting a listing ready. These give answers, not models."""
from __future__ import annotations

import re

from .core import color, num, pick, tool, upload, whole, words, yes

CUR = words("currency", "Currency sign", "$", 3, advanced=True)


def _cost(p):
    material = p.grams / 1000 * p.spool_price * (1 + p.waste / 100)
    power = p.hours * p.watts / 1000 * p.power_price
    machine = p.hours * p.printer_price / p.printer_life
    labour = p.minutes / 60 * p.wage
    parts = {"Filament": material, "Electricity": power, "Printer wear": machine, "Your time": labour, "Packaging and extras": p.extras}
    total = sum(parts.values())
    return parts, total


COST = [num("grams", "Filament used", 60, .1, 50000, "g", step=1), num("hours", "Print time", 3, .05, 2000, "h", step=.25), num("spool_price", "Price of a 1 kg spool", 20, .1, 1000, None), num("minutes", "Your time", 10, 0, 10000, "min", step=5), num("wage", "Your hourly rate", 15, 0, 1000, None),
        num("extras", "Packaging and extras", 1, 0, 10000, None), num("printer_price", "Printer price", 600, 0, 100000, None, advanced=True), num("printer_life", "Hours the printer will last", 5000, 100, 100000, "h", advanced=True), num("watts", "Average power", 120, 1, 3000, "W", advanced=True), num("power_price", "Electricity per kWh", .17, 0, 5, None, step=.01, advanced=True), num("waste", "Failed prints and waste", 10, 0, 100, "%", advanced=True)]


@tool("print_cost", "Print cost", "sell", "What a print really costs you, and what to charge.",
      [*COST, num("margin", "Profit you want", 40, 0, 95, "%", step=5), CUR], "calculator price estimate filament electricity", ("3D Print Cost Calculator",), "answer")
def print_cost(p):
    parts, total = _cost(p)
    m = lambda v: f"{p.currency}{v:,.2f}"
    return {"result": [{"label": k, "value": m(v)} for k, v in parts.items()] + [{"label": "Cost", "value": m(total), "main": True}, {"label": f"Price for {p.margin:g}% profit", "value": m(total / (1 - p.margin / 100)), "main": True}],
            "numbers": {"cost": round(total, 2), "price": round(total / (1 - p.margin / 100), 2)}, "notes": ["Shop fees and shipping are not included. The Shop profit tool adds them."]}


@tool("shop_profit", "Shop profit", "sell", "What you keep from an online sale after fees, shipping and costs.",
      [num("price", "Sale price", 25, .2, 100000, None), num("shipping_paid", "Postage the buyer pays", 5, 0, 10000, None), num("cost", "Cost to make it", 8, 0, 100000, None), num("shipping_cost", "Postage you pay", 5, 0, 10000, None),
       num("listing_fee", "Listing fee", .20, 0, 100, None, step=.01, advanced=True), num("sale_fee", "Sale fee", 6.5, 0, 50, "%", advanced=True, step=.1), num("pay_fee", "Payment fee", 3, 0, 50, "%", advanced=True, step=.1), num("pay_fixed", "Payment fee, fixed part", .25, 0, 100, None, step=.01, advanced=True), num("ads", "Advertising fee", 0, 0, 50, "%", help="Etsy takes 12 or 15% when its own off-site ad makes the sale.", advanced=True), num("target", "Profit you want", 30, 0, 80, "%"), CUR],
      "etsy fees calculator margin break even", ("Etsy Profit Calculator",), "answer")
def shop_profit(p):
    m = lambda v: f"{'-' if v < 0 else ''}{p.currency}{abs(v):,.2f}"
    rate = (p.sale_fee + p.pay_fee + p.ads) / 100
    fixed = p.listing_fee + p.pay_fixed
    gross = p.price + p.shipping_paid
    fees = gross * rate + fixed
    keep = gross - fees - p.cost - p.shipping_cost
    base = fixed + p.cost + p.shipping_cost - p.shipping_paid * (1 - rate)
    even = base / (1 - rate) if rate < 1 else None
    d = 1 - rate - p.target / 100
    want = max(0, (base) / d) if d > 0 else None
    return {"result": [{"label": "Buyer pays", "value": m(gross)}, {"label": "Fees", "value": m(fees)}, {"label": "Making and posting it", "value": m(p.cost + p.shipping_cost)}, {"label": "You keep", "value": m(keep), "main": True}, {"label": "Break-even price", "value": m(max(even, 0)) if even is not None else "none"}, {"label": f"Price for {p.target:g}% profit", "value": m(want) if want is not None else "not possible with these fees", "main": True}],
            "numbers": {"keep": round(keep, 2), "fees": round(fees, 2), "price_for_target": want and round(want, 2)}, "notes": ["The fees start at Etsy's usual US rates. Check your own shop's rates, because they change and differ by country.", "Tax is not included."]}


@tool("sales_plan", "Sales plan", "sell", "How many prints to sell each week to reach a goal, and if your printers can keep up.",
      [num("goal", "Profit you want each month", 500, 1, 1000000, None, step=50), num("profit_each", "Profit on each item", 9, .01, 100000, None), num("hours", "Print time for each", 3, .05, 500, "h", step=.25), whole("printers", "Printers", 2, 1, 500), num("run_hours", "Hours each printer runs a day", 14, 1, 24, "h", step=1), num("minutes", "Your time for each", 12, 0, 1000, "min", step=1), num("visit_rate", "Visitors who buy", 2, .1, 100, "%", step=.5), CUR],
      "business planner etsy goal week", ("Business Planner",), "answer")
def sales_plan(p):
    import math
    month = math.ceil(p.goal / p.profit_each)
    week = month / 4.345
    room = p.printers * p.run_hours * 7 / p.hours
    steps = [f"Print {math.ceil(week)} items this week, about {math.ceil(week / 6)} a day with one day off.", f"Set aside {week * p.minutes / 60:.1f} hours for finishing and packing.",
             f"Aim for about {math.ceil(week / (p.visit_rate / 100)):,} visitors a week. New photos and one new listing a week help most.", "On Sunday, compare what sold with this plan and change one thing."]
    notes = [] if room >= week else [f"Your printers can make about {int(room)} a week, which is not enough. You would need {math.ceil(week * p.hours / (p.run_hours * 7))} printers, a faster print or a higher price."]
    return {"result": [{"label": "Items a month", "value": f"{month:,}", "main": True}, {"label": "Items a week", "value": f"{math.ceil(week):,}", "main": True}, {"label": "Printers busy", "value": f"{min(week / room, 9.99) * 100:.0f}%"}, {"label": "Your hours a week", "value": f"{week * p.minutes / 60:.1f}"}],
            "steps": steps, "numbers": {"per_month": month, "per_week": round(week, 1), "capacity_per_week": round(room, 1)}, "notes": notes}


@tool("listing_text", "Listing text", "sell", "A title, tags and description for a shop listing, within Etsy's limits.",
      [words("item", "What it is", "Personalized name keychain", 80, required=True), words("who", "Who it is for", "kids, teachers, new drivers", 120), words("features", "Good things about it", "custom colors, lightweight, made to order", 200), words("size", "Size", "60 x 20 mm", 60), words("material", "Material", "PLA plastic", 60)],
      "etsy listing seo tags description title", ("Etsy Listing Generator",), "answer")
def listing_text(p):
    split = lambda s: [x.strip() for x in re.split(r"[,;|]", s) if x.strip()]
    who, feats = split(p.who), split(p.features)
    cap = lambda s: s[:1].upper() + s[1:]
    title = cap(p.item.strip())
    for extra in [f"Gift for {cap(w)}" for w in who] + [cap(f) for f in feats]:
        if len(title) + len(extra) + 2 <= 140:
            title += ", " + extra
    base = re.sub(r"[^\w\s'-]", "", p.item.lower()).split()
    if not base:
        raise ValueError("say what it is in a few words")
    tags = []
    pool = [" ".join(base), " ".join(base[-2:]), *(f"{w} gift" for w in who), *(f"gift for {w}" for w in who), *feats, f"3d printed {base[-1]}", f"custom {base[-1]}", f"{base[-1]} gift", "3d printed gift", "small gift idea", "made to order"]
    for t in pool:
        t = re.sub(r"\s+", " ", t.lower()).strip()
        if 2 < len(t) <= 20 and t not in tags:
            tags.append(t)
    desc = "\n\n".join(x for x in (f"{cap(p.item.strip())}, 3D printed to order.", "Why you'll like it:\n" + "\n".join(f"- {cap(f)}" for f in feats) if feats else "", ("A good gift for " + (", ".join(who[:-1]) + " and " + who[-1] if len(who) > 1 else who[0]) + ".") if who else "",
                                   "\n".join(x for x in (f"Size: {p.size}" if p.size else "", f"Material: {p.material}" if p.material else "") if x), "Fine layer lines are a normal part of 3D printing. Keep it out of hot cars and direct sun.") if x)
    return {"result": [{"label": "Title", "value": title}, {"label": "Tags", "value": ", ".join(tags[:13])}, {"label": "Description", "value": desc}], "numbers": {"title_length": len(title), "tags": tags[:13]},
            "notes": ["Say in the listing if you did not design the model yourself, and check that its license allows selling prints.", "Ask the assistant to rewrite this in your own voice."]}


@tool("listing_photo", "Listing photo", "sell", "Cleans up a product photo: square, brighter, with a plain background if you like.",
      [upload("image", "image", "Photo"), pick("background", "Background", "keep", [("keep", "Keep it"), ("plain", "Plain color")]), color("background_color", "Background color", "#f4f1ea", show_if={"background": ["plain"]}), num("brightness", "Brightness", 100, 50, 160, "%", step=5), num("space", "Space around it", 12, 0, 40, "%", step=1, show_if={"background": ["plain"]}), whole("pixels", "Picture size", 2000, 500, 3000)],
      "product mockup enhance background etsy", ("Listing Photo Enhancer",), "answer")
def listing_photo(p):
    import numpy as np
    from PIL import Image, ImageEnhance, ImageFilter, ImageOps
    from . import pictures as P
    im = P.open_image(p.image, 3000)
    rgb = ImageOps.autocontrast(im.convert("RGB"), cutoff=.5, preserve_tone=True)
    rgb = ImageEnhance.Brightness(rgb).enhance(p.brightness / 100)
    n = p.pixels
    if p.background == "plain":
        small = P.open_image(p.image, 700)
        mask = Image.fromarray((P.subject(small) * 255).astype(np.uint8)).resize(im.size, Image.BICUBIC).filter(ImageFilter.GaussianBlur(max(im.size) / 700))
        box = mask.point(lambda v: 255 if v > 128 else 0).getbbox()
        if not box:
            raise ValueError("nothing in that picture stands out; keep its background")
        rgb, mask = rgb.crop(box), mask.crop(box)
        k = n * (1 - 2 * p.space / 100) / max(rgb.size)
        size = tuple(max(1, round(v * k)) for v in rgb.size)
        rgb, mask = rgb.resize(size, Image.LANCZOS), mask.resize(size, Image.LANCZOS)
        out = Image.new("RGB", (n, n), p.background_color)
        at = ((n - size[0]) // 2, (n - size[1]) // 2)
        shade = Image.new("L", (n, n), 0)
        shade.paste(mask.point(lambda v: v * 70 // 255), (at[0] + n // 120, at[1] + n // 70))
        out.paste(Image.new("RGB", (n, n), "#000000"), (0, 0), shade.filter(ImageFilter.GaussianBlur(n / 70)))
        out.paste(rgb, at, mask)
    else:
        out = ImageOps.fit(rgb, (n, n), Image.LANCZOS)
    out = out.filter(ImageFilter.UnsharpMask(2, 60, 3))
    return {"photo": out, "result": [{"label": "Size", "value": f"{n} x {n} pixels"}], "notes": ["Buyers should see the real thing, so check that the colors still match your print."]}
