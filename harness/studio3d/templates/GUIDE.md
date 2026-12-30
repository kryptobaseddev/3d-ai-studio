# Making a template

A template is a design with a short form. It is data, never code, so a template from a stranger can't run anything.
There are two ways to make one.

**Saved choices.** Fill in any template the way you like it and save it. In data: `base` (the template it came from),
`values` (what was filled in) and `ask` (the settings to show first).

**A recipe.** A new shape, written as JSON:

```json
{
  "name": "Pen cup", "blurb": "A cup for pens.", "group": "home", "keywords": "pencil desk",
  "params": [
    {"name": "width", "type": "number", "label": "Width", "default": 80, "min": 30, "max": 200, "unit": "mm"},
    {"name": "height", "type": "number", "label": "Height", "default": 95, "min": 30, "max": 200, "unit": "mm"},
    {"name": "text", "type": "text", "label": "Words", "default": "Ada", "max": 20},
    {"name": "color", "type": "color", "label": "Color", "default": "#3a86ff"}
  ],
  "recipe": {
    "sums": {"inside": "width - 5"},
    "checks": [{"if": "height > width * 4", "say": "That would tip over. Make it wider."}],
    "parts": [
      {"name": "cup", "color": "{color}", "shape": {"op": "cut",
        "from": {"op": "cylinder", "width": "width", "height": "height"},
        "take": [{"op": "cylinder", "width": "inside", "height": "height", "at": [0, 0, 2]}]}},
      {"name": "words", "color": "#ffffff", "shape": {"op": "text", "text": "{text}", "size": 14, "height": 1,
        "max_width": "width * 0.6", "turn": [90, 0, 0], "at": [0, "-width/2 + 0.6", "height/2"]}}
    ],
    "notes": ["Print it standing up."]
  }
}
```

## Settings

`type` is number, integer, text, bool, choice or color. Numbers need `min`, `max` and `default`. A choice needs `choices`, as words or
`{"value", "label"}`. Also: `label`, `unit`, `help`, `step`, `required`, `advanced` (shown under More choices), `show_if`
(`{"style": ["round"]}`). Groups: names, pictures, home, parts, play, wear, change, sell.

## Numbers

Millimeters and degrees. Any number can be a sum: settings and `sums` by name, `+ - * / %`, comparisons, `and or not`, `a if b else c`,
and `min max abs round floor ceil sqrt sin cos tan`. Words can hold settings in braces: `"Hello {text}"`.

## Shapes

Every shape stands on z = 0 and is centered in x and y.

| op | needs | may have |
|---|---|---|
| box | size [x, y, z] | corner, edge |
| cylinder | width, height | top (width at the top) |
| tube | width, hole, height | |
| ball | width | centered on 0 in z too |
| prism | sides, width, height | |
| plate | width, height | kind (rounded, circle, heart, star, hexagon, shield, flower, cloud, cat, ...), depth, edge |
| text | text, size, height | font (bold, rounded, script, serif, chunky, plain, typewriter, bubble, chewy, comic, retro, groovy, poster, elegant, fancy, roman, brush, marker, space, pixel, army, stencil, western, spooky, gothic), max_width, max_height |
| outline | points [[x, y], ...], height | round, edge. Not centered |
| turned | points [[distance from the middle, z], ...] | |
| thread | width, pitch, height | |
| join, hull, overlap | of [shapes] | |
| cut | from (shape), take [shapes] | |
| round, bevel | from (shape), by | edges (all, top, bottom, upright) |
| hollow | from (shape), wall | open (top, bottom, none) |

`edge` rounds the top edge. Any shape can also have `turn` [x, y, z], then `at` [x, y, z]; `mirror` "x", "y" or "z"; `size_by`; `if`; and
`repeat` with a counter `i` (or the name in `as`) to use in its sums.

## Parts

Each part has one `color`. Parts with the same `piece` print joined; other pieces are laid side by side. `repeat` on a part makes several.
Lay each piece the way it should print, without supports, and sink joined parts 0.01 mm into each other. Moving parts need a gap of about
0.3 mm.

## In the app and in files

New templates shipped with the app are folders in `templates/shipped/<id>/` with `template.json` and `picture.webp`. A person's own are in the
config folder. A `.template` file is a zip of one or more such folders. Bringing one in reads only the names, kinds and sizes it knows,
redraws the picture, checks every sum and shape, and makes one design to prove it works. Limits: 3000 steps, 400,000 triangles, 20 seconds.
