<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/identity/lockup-on-dark.svg">
    <img src="brand/identity/lockup-on-light.svg" alt="Bambuly" width="280">
  </picture>
</h1>

Say it, see it, print it. Bambuly runs your Bambu Lab printers, print jobs, filament and 3D models from one app, on your own computer or NAS,
and on your phone. [Website](https://kryptobaseddev.github.io/bambuly/), [what's new](https://kryptobaseddev.github.io/bambuly/changes.html)

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/pictures/chat.webp">
  <img src="docs/pictures/tour.webp" alt="A slideshow of Bambuly: the chat, the templates, changing a template, the Library, the build plate, a running print, the filament and the connected agents">
</picture>

## A look around

Select a picture to see it in full.

| Say what you want | Start from a template | One Library |
|:---:|:---:|:---:|
| [<img src="docs/pictures/chat.webp" width="270" alt="The chat with a headphone hook Claude made, sliders for its size and a choice of filament">](docs/pictures/chat.webp) | [<img src="docs/pictures/templates.webp" width="270" alt="The templates in the Library, such as signs, keychains and cake toppers">](docs/pictures/templates.webp) | [<img src="docs/pictures/library.webp" width="270" alt="The models in the Library, with your own and those shared with you">](docs/pictures/library.webp) |
| **Change words, sizes and colors** | **Arrange, paint and cut** | **Know your filament** |
| [<img src="docs/pictures/template.webp" width="270" alt="A name keychain template with its lettering choices and a live preview">](docs/pictures/template.webp) | [<img src="docs/pictures/plate.webp" width="270" alt="A build plate with name tags, a turtle and a fish in several colors">](docs/pictures/plate.webp) | [<img src="docs/pictures/filament.webp" width="270" alt="The filament in each slot of the printer, with what is left">](docs/pictures/filament.webp) |
| **Follow the print** | **Settings that suit the model** | **Bring your own agents** |
| [<img src="docs/pictures/printer.webp" width="270" alt="A printer at 62%, with its temperatures and the filament in each slot">](docs/pictures/printer.webp) | [<img src="docs/pictures/guide.webp" width="270" alt="The print guide, opened at PETG">](docs/pictures/guide.webp) | [<img src="docs/pictures/agents.webp" width="270" alt="The agents and devices connected to Bambuly">](docs/pictures/agents.webp) |

It works the same on a phone, in light and dark.

<img src="docs/pictures/phone.webp" alt="Five phone screens: the chat, a template, a running print, the filament and the build plate">

## What it does

- **Get a model.** Say what you want to Claude, use a photo, pick one of about 96 design tools and 16 templates, search model sites, or bring
  your own STL, 3MF, OBJ, PLY or GLB file. Bambuly's own models stay editable: change the words, sizes and colors any time.
- **Keep it in one Library.** Your models and templates sit in one place, next to the templates that come with Bambuly. Add whole folders at
  once. Everything you add is private until you share it with the others on your Bambuly.
- **Make it ready.** It turns the part to its strongest low-support direction, adds thin snap-off fins under overhangs, and slices with
  Bambu Studio's own slicer. For the A1 you can add OrcaSlicer. All print settings are there with search, and on the build plate you can
  arrange, paint and cut, and give each model its own settings.
- **Get settings that suit the model.** Bambuly looks at the shape, the filament and the printer, and says why it picks what it picks. What it
  knows comes with its sources and grows without an update ([how](docs/KNOW.md)). Your own setting always wins.
- **Print and watch.** Live status, camera, light, speed, pause and cancel, in several colors. Every print waits for your yes. Your phone can
  tell you when it is done or needs you.
- **Know your filament.** Bambuly takes what each print used off the right spool, adds up your stock and says what runs low. Barcodes, labels
  and NFC tags are there if you want them.
- **Let agents help.** Claude Code and other MCP apps get the same tools, each with a key of its own. What costs money or starts a print
  needs you, unless you switch that on.
- **Share it at home.** Everyone has their own account, and roles say who may use the printers, the filament or your Claude key.
- **Find out what went wrong.** A log keeps errors and events without names or keys. Under Settings, Help, you can report a problem with the
  useful part of it filled in, and you see every word before you send it.

It works with the H3C and A1. It is young: the first prints on a real H3C have worked, and the A1 has so far only been simulated.
Print something small first.

## Start it

You need Docker, on a computer or a NAS. Everything is in one image, Bambu Studio's slicer too, and [compose.yaml](compose.yaml) is the only file.

```bash
curl -LO https://raw.githubusercontent.com/kryptobaseddev/bambuly/main/compose.yaml
docker compose up -d
```

Open http://localhost:8765, or the machine's address from a phone, and make your account straight away: the first person to open it becomes the admin, who can add others. Bambuly then looks for your
printers. An Apple silicon Mac runs the image through Rosetta, which OrbStack does by itself and Docker Desktop has a switch for.

**Updates** are a button under Settings. It keeps a copy of your data first, and goes back by itself if the new version doesn't start
([how](docs/UPDATES.md)). For that, a second small container holds the Docker socket, which is full control of the machine. `UPDATER=0` in `.env` leaves it out.

**On a NAS, behind a reverse proxy, or on your phone:** [docs/NAS.md](docs/NAS.md). It has the settings for Nginx Proxy Manager, Tailscale
and your own folders.

**Without Docker**, with Python 3.12 or newer, Node 22.18 or newer and Bambu Studio on this computer:

```bash
python3 -m venv .venv && .venv/bin/pip install -r harness/requirements.txt
cd web && npm ci && npm run build && cd ..
./bin/studio3d app serve
```

`./bin/build-native` makes it faster if you have Rust.

## What your printer allows

| Printer setting | What works |
|---|---|
| Normal, with Bambu's cloud | Status, filament and problems |
| LAN Only Liveview on | The H3C's camera too. The cloud keeps working |
| Developer Mode | Everything, starting prints included. It turns off Bambu's cloud and phone app for that printer |

Access codes and keys stay on the machine that runs Bambuly, and go only to the printer or service they belong to.

## How it is built

A web server (TanStack Start, React, Better Auth, TanStack AI) is the only door. Behind it, a private engine does the work: Rust for more and
more of it, Python for the rest.

| Read | About |
|---|---|
| [docs/APP.md](docs/APP.md) | How the parts fit, and adding to them |
| [docs/MCP.md](docs/MCP.md) | Agents |
| [docs/MAKER.md](docs/MAKER.md) | The chat, Meshy and Blender |
| [docs/TOOLS.md](docs/TOOLS.md) | Design tools and templates |
| [docs/ENGINE.md](docs/ENGINE.md) | The exact modeling engine |
| [docs/FIND.md](docs/FIND.md) | Searching model sites |
| [brand](brand/README.md) | Logo, colors and type |

Tests: `PYTHONPATH=harness .venv/bin/python -m pytest tests -q`, after building `web/`. `python3 docker/check.py IMAGE` uses a finished image the
way a person does.

## Help build it

Bambuly is open source, and people build it together in the open. Ideas, problems and results from your own printer help as much as code.

- [Share an idea](https://github.com/kryptobaseddev/bambuly/issues/new?template=idea.yml)
- [Report a problem](https://github.com/kryptobaseddev/bambuly/issues/new?template=problem.yml)
- [How to contribute](CONTRIBUTING.md), with or without code

## Credits and license

Bambuly's code is [MIT](LICENSE). The Bambuly name and logo are not part of that license; the logo, colors and fonts are in
[brand](brand/README.md). Snap-off fins are made by [support-fins](https://github.com/gittrahan/support-fins) (MIT). Filament data comes
from [Open Filament Database](https://openfilamentdatabase.org) and [SpoolmanDB](https://github.com/Donkie/SpoolmanDB) (MIT). The Docker image
also contains [Bambu Studio 02.09.02.62](https://github.com/bambulab/BambuStudio/tree/v02.09.02.62), unchanged, as a separate program under its
own license ([AGPL-3.0](docker/BAMBU-STUDIO-LICENSE)). Ideas, but no code, came from
[SpoolEase](https://github.com/yanshay/SpoolEase) and [Bambuddy](https://github.com/maziggy/bambuddy).

Bambuly is not made or endorsed by Bambu Lab.
