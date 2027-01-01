# Design tools

96 ready-made tools, plus templates (below). A person fills in a short form in the Library; an agent uses `design_tools`, `design_tool_details` and
`design_make` over MCP; a terminal uses `./bin/studio3d tools list|show|make`. All three run the same code.

```bash
./bin/studio3d tools list "box with a hinged lid"
./bin/studio3d tools show hinged_box
./bin/studio3d tools make hinged_box --params '{"width": 90, "text": "Tea"}'
./bin/studio3d tools make --change tea-hinged-box --params '{"height": 40}'
```

Each design gets an STL (all pieces laid out on the plate), one STL per piece, a color 3MF for Bambu Studio, a GLB and a picture.

The app's form is live: each change asks for a `look`, which builds the design and writes only the GLB (about 0.05 s for most tools). The STL and 3MF
are written when someone prints or downloads. An `example` on a setting is what the app fills in at first, so there is something to see; agents never
get it by default.

**Lettering:** 25 fonts in `tools/data/fonts/`, unchanged from Google Fonts, with their licenses beside them. They ship with the app so a design looks the
same on every computer. To add one, put `<id>.ttf` there with its license and add it to `FONT_CHOICES` in `shapes.py`.

**In Rust:** every tool is built by `rust/tools`. `core.build` asks it
first and uses the Python function only when the Rust part is off (`STUDIO3D_RUST=0`) or doesn't have the tool; `studio3d_native.tool_ids()` lists
what it has. Reading what people fill in (`forms.rs`), the layout on the plate (`rows.rs`) and writing the files (`files.rs`) are there too,
compared by `tests/test_forms_match.py` and `tests/test_files_match.py`. The list of tools and settings is `tools/tools.json`, written from the
Python ones by `scripts/print_tables.py`; run it after changing one. `rust/designs` lists, finds and makes designs from it (`tests/test_designs_match.py`). A changed tool must be changed in both:
`tests/test_tools_match.py` builds each one with random settings on both sides and compares names, notes, errors, sizes and where every part lies
(`TOOL_SEEDS=60` tries more). In `rust/tools`, `kit.rs` is the twin of `shapes.py`, `text.rs` draws the lettering exactly as FreeType and matplotlib do,
and `sums.rs` rolls numpy's dice, so a snowflake or maze keeps its number.
`photo.rs`, `areas.rs` and `panes.rs` read and sort pictures step by step as Pillow, scipy and scikit-image do, so a picture gives the same outlines and
colors; `svg.rs` reads drawings. A tool that changes a model gets it opened by `rust/designs/src/build.rs`, which keeps the last three; Split colors reads its painted 3MF itself (`painted.rs`). `inside.rs` finds the room in a model on a grid, `onto.rs` and `lay.rs` place words and
pictures and also draw what their editor shows (`onto.look`).

## Fixed and Custom

- **Fixed:** a finished shape, such as a downloaded STL. It can be resized, cut and added to, but it has no settings. Words and pictures
  go on it in their own screen (docs/APP.md, "Adding text and images") or with `add_to_model`, and stay changeable.
- **Custom:** built from settings, so it can be changed again. `origin.adjustable()` decides, from how the file was made.
- **Template:** a Custom model kept as a starting point. A 3D file kept as a template stays Fixed.

The words are only in `web/src/ui/Kind.tsx`; in code the field is `adjustable`. A person can ask for a Custom copy of a fixed model:
`measure.suits` says first how well it would rebuild.

## Templates

A template is a design kept as data, so it can be shipped, saved, shared and brought in without running anyone's code. It shows up beside the
ready-made tools everywhere: the screen, the chat, the command line and MCP. Two sorts:

- **A saved design:** a tool or template with its settings filled in, its own copy of any picture or model, and a choice of what to show first.
- **A recipe:** simple shapes with sizes that can be sums, such as `width - 4`. The format is in
  [GUIDE.md](../harness/studio3d/templates/GUIDE.md); agents get it from `template_guide`.

| Where | What |
|---|---|
| `harness/studio3d/templates/shipped/<id>/` | Ships with the app: `template.json`, `picture.webp`, `files/` |
| `<config folder>/library/<id>/v<n>/` | A person's own, kept by the Library (docs/APP.md). `templates list` shows the ids. |
| `something.template` | A zip of one or more of these folders, for sharing |

```bash
./bin/studio3d templates list
echo '{"name": "Tea box", "base": "hinged_box", "values": {"width": 90}}' | ./bin/studio3d templates save
./bin/studio3d templates share <id>           # writes a .template file
./bin/studio3d templates add tea-box.template # or an STL, 3MF, OBJ, PLY or GLB
```

To ship one: make it in the app, share it, unzip it into `shipped/` and run `tests/test_templates.py`.

A model built in the chat can be kept as a template too. It holds the chat's script, runs in the sandbox, and stays in this copy of the app: it can't be
shared, and a template file with a script in it is refused.

**A template file is untrusted.** Sums are read by a small parser with a fixed list of words, never run. Only known file names come out of the
zip, with size limits; pictures are redrawn; steps, triangles and time are capped; and each template is test-built before it is kept.

Shipped now:

| Template | What it is |
|---|---|
| `battery-box` | A tray with a round nest for every battery. |
| `cable-comb` | Keeps a row of cables tidy and evenly spaced. |
| `card-stand` | Slots for SD cards, microSD cards and USB sticks. |
| `corner-guard` | Covers a sharp table corner. |
| `door-wedge` | Holds a door open, with ridges that grip. |
| `funnel` | A funnel in the size you need. |
| `furniture-riser` | A cup that lifts a table or bed leg. |
| `headphone-hanger` | Hangs headphones under a desk or shelf. |
| `hose-adapter` | Joins two hoses or pipes of different sizes. |
| `key-rack` | A name plate for the wall with hooks for keys. |
| `medal` | A prize medal with a place, a name and a loop for ribbon. |
| `napkin-ring` | A ring for the table with a name standing on it. |
| `plant-marker` | A name on a spike for pots and garden beds. |
| `toothbrush-stand` | Holds toothbrushes and a tube, and lets water drain. Two parts that push together. |
| `tube-squeezer` | A key that rolls up toothpaste or paint tubes. |
| `wall-hook` | A strong hook for coats, bags or keys. It prints on its side. |

## Adding a tool

Write a function in `harness/studio3d/tools/` with the `@tool` decorator and its settings; the form, the command and the MCP entry come from
that. Return a `Build` of `Part`s. Parts with the same `piece` print joined; other pieces are laid out side by side. Geometry helpers are in
`shapes.py`. Put a 320 x 240 picture in `tools/data/pictures/<id>.webp`. `tests/test_tools.py` builds every tool and checks that it is solid,
sits on the plate and fits a printer. If parts must move or fit together, add a test that moves them.

Then run `scripts/print_tables.py`, which lists the tools for the Rust engine. A test fails until you do.

A tool that needs certain print settings names them in `print_with`; the person's own go on top. A `Build` with `laid=True` keeps its pieces where
the tool put them, and goes to the print screen as a 3MF when it has several colors. `show` holds the parts put together, for the preview, when the plate hides what matters.

Settings with `moves=("words", "x")` go under Position, and the part of that name can be dragged on the preview.

Rules: raise `ValueError` with a sentence the person can act on. Lay parts out the way they should print, without supports. The print step
does not turn them or add fins. No brand names, logos or characters: make a generic version.

## What there is

The last column names the STL Buddy tools whose job each one does. The code and shapes are our own.

### Names and gifts

| Tool | What it does | Covers |
|---|---|---|
| `name_sign` | A name or short phrase as a desk sign, door plate or outlined lettering. | Name Maker, Nameplate Maker, Text Maker, Family House Sign Maker, Kifuda Maker |
| `initial_sign` | One large letter with a full name running across it. | Name Maker, Initial & Name Keychain |
| `name_keychain` | A name tag with a ring hole, as an outline or on a shape. | Keychain Maker, Initial & Name Keychain, Botanical Keepsakes |
| `cake_topper` | A name, number or message on stakes that push into a cake. | Cake Topper |
| `letter_beads` | A set of beads that spell a word on a cord. | Letter Bead Factory |
| `balloon_letters` | Puffy letters and numbers that look like foil balloons. | Balloon Letter Maker |
| `name_cuff` | An open cuff bracelet with a word around it. | Text Bracelet Maker |
| `qr_sign` | A code people can scan, for a link, Wi-Fi, menu or contact details. | QR Code Builder, Image to Pay Wand |
| `hidden_tag` | A tag with a sealed pocket for an NFC sticker or a magnet. | NFC Tag Maker, Magnet Maker |
| `jar_label` | A label that clips over the edge of a jar, bin or basket. | Pantry Flags |
| `phone_grip_top` | A named cover that sticks on a round phone grip. | Phone Grip Name Maker |
| `spirit_bell` | A hand bell with a team name and number. | Sports Spirit Bell Maker |
| `chain` | A chunky chain that prints already linked, with an optional name pendant. | Hype Chain Factory, Mickey Wreath Maker |
| `ornament` | A hanging ornament in a holiday shape, with names and a year. | Christmas Ornament Maker, Christmas Knits, Gingerbread Name Ornament Factory, Family Tree Ornament Maker, Mickey Wreath Maker |
| `bauble` | A hollow-looking round ornament with twists, facets or ribs. | Geometric Ornament Maker |
| `snowflake` | A new snowflake every time. Change the number to get another one. | Snowflake Maker |
| `song_plaque` | A music-player plaque with a song, an artist, a photo and a code to scan. | Song Plaque Maker |
| `sound_wave` | A voice message or song clip turned into a plaque or keychain. | Sound Wave Maker |
| `star_map` | The real night sky over a place at a date and time. | Star Map Maker |

### Pictures

| Tool | What it does | Covers |
|---|---|---|
| `picture_keychain` | A picture as a keychain. | Keychain Maker, Photo to Charm |
| `charm` | A small picture charm for a bracelet, zipper or shoe. | Photo to Charm |
| `picture_ornament` | A picture as a hanging ornament. | Christmas Ornament Maker |
| `earrings` | A matching pair, one mirrored. | Earring Maker |
| `magnet` | A picture with a hole on the back for a round magnet. | Magnet Maker, Image to Badge Reel |
| `coaster` | A drinks coaster with your picture and a rim. | Coaster Maker |
| `badge_reel` | A picture cover for a work or nurse badge reel. | Image to Badge Reel |
| `straw_topper` | A picture that slides onto a drinking straw. | Image to Straw Topper |
| `hair_tie_holder` | A picture card that hair ties wrap around. | Image to Hair Tie Holder |
| `can_opener` | A picture keychain that lifts drink-can tabs and saves your nails. | Image to Nail Saver |
| `phone_stand` | Your picture holds up a phone. | Image to Phone Holder |
| `note_holder` | A tray for sticky notes with your picture standing behind. | Image to Sticky Note Holder |
| `picture_holder` | Holds a candle, soap or sanitizer bottle in front of your picture. | Bath & Body Works Candle Holder, Bath & Body Works Soap Holder, Bath & Body Works Hand Sanitizer Holder |
| `cap_topper` | A picture that pushes onto a tube or bottle cap. | Image to Hand Cream Topper |
| `bag_charm` | A picture that buttons into the holes of a rubber tote or clog. | Bogg Bag Charm Builder |
| `trinket_tray` | A small tray in the shape of your picture. | Photo to Trinket Tray, Cocktail Glass Tray Maker |
| `play_cookie` | A pretend decorated cookie for a play kitchen or tray display. | Image to Cookie, Cookie Decorator |
| `lithophane` | A photo that appears when light shines through it. | Lithophane Maker, Image to Lampshade, Lithophane Card Builder |
| `filament_art` | A shaded picture made by stacking thin layers of a few filaments. | Filament Art Factory, Lithophane Maker |
| `cookie_cutter` | A cutter in any shape, with an optional stamp for the details. | Cookie Cutter Factory |
| `stained_glass` | A picture as colored see-through panes with dark lines between them. | Photo to Stained Glass |
| `papel_picado` | A picture or words cut out of a thin banner with a scalloped edge. | Photo to Papel Picado |
| `svg_to_model` | Gives a flat drawing or logo thickness, keeping its colors. | SVG to STL |
| `picture_to_model` | Turns a drawing or logo into a raised model. For a full 3D figure from a photo, use the Make screen. | Image to STL |

### Home and storage

| Tool | What it does | Covers |
|---|---|---|
| `tool_tracer` | Traces things in a photo and makes a tray with a fitted hole for each. | Photo to Organizer, Bathroom Organizer |
| `tray` | A tray or drawer organizer with as many compartments as you need. | Storage Tray Generator, Storage Drawer Organizer, Drawer Organizer, Purse Organizer, Snack Tray Maker, Bathroom Organizer |
| `stacking_bin` | An open-front bin that stacks on others like it. | Stacking Bin Builder |
| `grid_bin` | Bins and base plates that fit the popular 42 mm Gridfinity system. | Modular Storage Builder |
| `pen_case` | A case for insulin and peptide pens that stacks on printed feet or bumpers, with a lift-out tray, pinned hinges and a logo on the lid. | |
| `hinged_box` | A box with a lid that prints already joined, with a click-shut catch. | Hinged Box Maker |
| `lidded_box` | A box in any shape with a lid that presses on. | Stocking Box Maker, Stackable Canister Maker |
| `screw_jar` | Round jars with threads that stack into each other, and a matching lid. | Stackable Canister Maker |
| `drawers` | A cabinet with sliding drawers, for the desktop or screwed under it. | Under-Desk Drawer Maker, Storage Tower Builder |
| `swing_tower` | A stack of trays that swing out round one post. | Storage Tower Builder |
| `dispenser` | Fill it from the top and take items from the bottom. | Gravity Dispenser |
| `pegboard` | Hooks, bins and racks that plug into a pegboard. | Pegboard Organizer |
| `shelf` | A small wall shelf with braces and screw holes. | Custom Shelf Builder |
| `plant_pot` | A planter with a pattern, drain holes and a saucer. | Plant Pot Maker |
| `cup_sleeve` | A sleeve or holder for a coffee cup, can, bottle or ice cream tub. | Coffee Sleeve Maker, Koozie Maker, Ice Cream Pint Maker |
| `soap_dish` | A dish with raised slats so soap can drain and dry. | Bath & Body Works Soap Holder, Bathroom Organizer |
| `name_organizer` | Letters that are hollow, so pens stand in your name. | Name Organizer |

### Parts and fixings

| Tool | What it does | Covers |
|---|---|---|
| `bracket` | A strong corner bracket sized to your project. | Bracket Maker |
| `bolt` | Threaded bolts, matching nuts and washers in metric or your own size. | Bolt Factory |
| `spacer` | A ring, tube or foot in the exact size you need. |  |
| `cable_clip` | Snap-in clips that hold cables along a desk or wall. |  |

### Games and toys

| Tool | What it does | Covers |
|---|---|---|
| `dice` | Number dice from 4 to 20 sides, or a six-sided die with your own words. | Dice Generator |
| `tic_tac_toe` | A board with pieces, in classic X and O or two shapes you choose. | Tic Tac Toe Builder |
| `jigsaw` | A picture or name cut into jigsaw pieces with a tray. | Make It A Puzzle |
| `maze_box` | A tube that only opens if you find the way through a hidden maze. | Maze Box Maker, Evil Box |
| `marble_run` | Track pieces and posts that plug together into a marble run. | Marble Machine |
| `clicker` | A fidget clicker with your picture or letter on top of a keyboard switch. | Clicker Factory, Image to Clicker, Letter & Character Clickers |
| `fidget_slider` | Two halves that slide and snap between magnets. | Sliding Fidget Maker |
| `flexi` | A wiggly print-in-place toy made from a shape, a word or a picture. | Flexi Maker |
| `turtle` | A round little turtle with a name, number or picture word on its shell. | Sports Turtles, Shelf Sitter Maker |
| `potion_bottle` | A hollow fantasy bottle with a stopper and a label. | Potion Set Builder, Make It a Potion |
| `terrain` | Landscape tiles for tabletop games that match up edge to edge. | Terrain Factory |

### Wear and dress up

| Tool | What it does | Covers |
|---|---|---|
| `party_glasses` | Fun glasses with shaped frames, words on top and optional ears. | Party Shades Maker |
| `space_sword` | A sword with a blade that slides out of the handle. | Lightsaber Maker |
| `space_helmet` | An original sci-fi helmet sized to your head, split to fit the printer. | Mandalorian Forge |
| `armor_cuff` | Forearm or shin armour fitted to your measurements. | MyFit |

### Change a model

| Tool | What it does | Covers |
|---|---|---|
| `any_model` | Your own model at the size and number you want. |  |
| `add_text` | Puts raised or cut-in lettering, or an SVG logo, on any side of a model. | STL Customizer, Surface Art Studio |
| `add_texture` | Covers a model in knit, scales, hexagons, waves and more, and keeps the bottom flat. | Texture Studio |
| `split_model` | Cuts a big model into pieces that fit your printer, with pegs to line them up. | Model Splitter, Make It Life Size, Make It A Puzzle |
| `hollow_model` | Empties the inside to save filament, with an open bottom or drain holes. | Make It Wearable, Make It a Potion |
| `make_wearable` | Turns a head or mask model into something you can wear, with a neck hole and eye holes. | Make It Wearable |
| `make_holder` | Cuts a fitted hole into any model for a can, candle, pens, a plant or an exact measure. | Koozie Maker, Measuring Cup Maker, Make It a Potion, Bath & Body Works Candle Holder, NFC Tag Maker |
| `mold` | A two-part mold around your model for casting soap, wax, plaster or silicone. | Mold Maker |
| `flat_base` | Slices the bottom flat so a model stands up, and can add dangling legs to sit on a shelf. | Shelf Sitter Maker |
| `make_flexi` | Cuts joints into a long, flat-bottomed model so it wiggles. | Flexi Cutter |
| `split_colors` | Turns a painted 3MF into one solid part for each color. | Color Splitter |

### Sell your prints

| Tool | What it does | Covers |
|---|---|---|
| `print_cost` | What a print really costs you, and what to charge. | 3D Print Cost Calculator |
| `shop_profit` | What you keep from an online sale after fees, shipping and costs. | Etsy Profit Calculator |
| `sales_plan` | How many prints to sell each week to reach a goal, and if your printers can keep up. | Business Planner |
| `listing_text` | A title, tags and description for a shop listing, within Etsy's limits. | Etsy Listing Generator |
| `listing_photo` | Cleans up a product photo: square, brighter, with a plain background if you like. | Listing Photo Enhancer |

## Not covered here

STL Buddy's Image Creator draws a picture from words, which needs a paid image service.

## Not tested yet

Nothing here has been printed. Fits are checked in the computer: threads turn, hinges close, drawers slide, the maze has a way out. The default gaps
suit a tuned 0.4 mm nozzle, and most tools have a gap setting. The color 3MF has not been opened in Bambu Studio.
