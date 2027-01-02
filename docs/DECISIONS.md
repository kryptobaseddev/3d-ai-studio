# What was asked for and decided

Everything asked for and decided for Bambuly, with where it stands. Check new work against this list before calling something finished, and change the
line in the same pull request that changes the facts. Last full check: 2027-01-01, by running every terminal command, every agent tool (with a pretend
H3C), 215 API addresses and every screen on a phone and a computer.

- **Live**: in a released version, and seen working in that check.
- **Built**: written and tested, in the next version.
- **Try it**: live, but only a real printer, phone or paid account can prove it, and nobody has yet.
- **Open**: asked for, not finished.
- **Later**: put off on purpose.

## Rules that never change
| Decision | Where it is kept |
|---|---|
| A print and a paid step need a person's yes. Each agent's key has two switches, off at first, that allow prints or credits without asking. A third allows reports. | `rust/app`, `tests/connect.test.mjs` |
| Heating, fans, moving and loading are only for a person at the page. Never a tool, never the chat. | `hands_on` in `rust/printers` |
| Keys and printer codes are typed by a person in the app, and never shown again. | Settings, Printers |
| Only Bambu Lab printers. A person's own setting always wins over ours. | `rust/settings`, docs/KNOW.md |
| Programs under the GPL or AGPL are read for facts; no code of theirs is used. | CLAUDE.md |
| No way around a model site's sign-in or terms. | docs/FIND.md |
| One `main`, one image, one compose file. The app never gets the Docker socket. | docs/UPDATES.md |
| The home app is open under MIT. A paid cloud would be a separate, private project. | README |
| American English, no help text that is always on screen, every screen checked at phone size. | web/ |
| Nothing is dropped only to get rid of Python. Every old command stays, `manifest` and `slicer install` too. | `rust/cli` |

## Printing
| Asked for | State |
|---|---|
| Tuned settings by goal (everyday, strong, fast, pretty), every Bambu setting changeable, saved sets with undo | Live |
| Turn a part so it is strongest where it is pulled | Live |
| Hinges turn on M3 screws, no printed pins; hinges that print in place stay an option | The standard in the print guide and for agents. The pen case follows |
| Hinge, snap and latch designs tested over thousands of openings, without using AI | Built (docs/JOINTS.md). An estimate. Try it: compare with real prints |
| Snap-off fins that are easy to remove, placed by the app or by hand | Live. Try it: no real print with fins yet |
| PETG without strings | Live settings. Try it: the cooler test print has no result yet |
| Prints in several colors, with what the colors cost | Live. Try it with more than one color |
| Snap-off fins with several colors, or on a build plate | Live. Try it: no real print yet |
| A brim that touches a part only at small points, so it peels off like the fins | Live. Try it: no real print yet |
| No supports in screw holes, notches and short bridges | Live. Try it on the hinge test |
| Start, pause, stop, speed, light, drying, camera, problems explained | Live on the H3C. Try it on the A1 |
| Leave one failed model out and finish the rest | Live. Try it |
| Follow active prints on a screen of their own | Live |
| Look through the files on the printer, and timelapse | Live. Tried with the pretend printer |
| OrcaSlicer as a second slicer | Live for the A1. The H3C follows once OrcaSlicer itself can slice for it, which is in work there |
| Print a file that is sliced already, as it is | Done in the app, for agents and in the terminal. Tried with the pretend printer |
| One button that sets up a printer or a filament: test prints one after another, followed by the app, the person says what came out, and the settings follow | Built for ten printers, sliced with the real slicer. Try it: no test has been printed for real |
| A list of the supported printers with what they can do: H3C, A1, A1 mini, A2L, P1P, P1S, P2S, X1C, H2S, P3C | Built. Prints start from the app on the H3C and A1 only |
| Ask before the bed is used: is the plate on and empty? | Live. Try it |

## The build plate, as in Bambu Studio's Prepare
| Asked for | State |
|---|---|
| Move, turn, size, lay flat, mirror, copy, fill, arrange, lock, cut with pegs, split, join, undo | Live |
| Paint colors with a brush, by side, by height, by part | Live |
| Print settings for one model | Live |
| Paint where supports go or never go, and where the seam goes | Live |
| Pick several models at once: move, copy, line up, set, remove | Live |
| Paint through thin walls, see inside a model, measure between two points | Live |
| Several plates in one project | Live |
| Dovetail and snap joints when cutting | Live. Try it: how tight they sit needs a real print |
| Layer height that changes with the shape | Live |
| Gap fill when painting, and a view of parts taken apart | Live |

## Models and designs
| Asked for | State |
|---|---|
| Models from words and photos in the chat, with sliders; a picture first, then 3D | Live. Try it: Meshy and Blender with a real account in Docker |
| Blender and Sculta set up by the app, without a window | Live |
| 96 ready-made tools; templates people save, change, share and bring in; STEP files | Live |
| Every model is Fixed or Custom; a Fixed one can be made Custom by the chat | Live |
| Words and pictures on any finished model, moved by hand, with depth | Live |
| Live preview in place of "Make it", fonts, colors and sizes at hand | Live |
| One Library: models and templates, bulk upload, private until shared | Live |
| NAS folders for data, set in Compose | Live |
| Find on model sites, bring in with creator and license, by link, by agents too; temporary files purged | Live. Try it: Thingiverse with a real key |
| Files from a phone in the chat | Live. Try it on an iPhone |

## The chat
| Asked for | State |
|---|---|
| Knows it is Bambuly and what it can do, never sends people elsewhere, remembers between chats | Live |
| Buttons, sliders and colors made on the fly; proper formatting; old and new compared; preview stays on phones | Live |
| Beside any model and aware of the screen; changes settings, filament and plates; looks through the camera | Live |
| Always the newest Claude Opus | Live |
| Chats are kept and easy to find again: one list with search, under the model's name, which a person can change | Built |
| Rules for agents on naming models | Built. Try it: a new model with the real Claude |
| See what Claude and Meshy cost: coins in the chat, a page with every cost, this month in the account menu that replaced the gear | Built. Try it: a real Claude and Meshy account |

## Filament
| Asked for | State |
|---|---|
| SUNLU, ELEGOO and Bambu Lab catalog with named colors and weights | Live |
| Add by barcode, product code or NFC; several at once; storage places; stock counts; labels | Live. Try the barcode and NFC on a phone |
| Filament used is counted by itself, and an unknown spool is asked about | Live |
| Settings measured for a filament are kept for it, on each printer, with undo | Built |
| Which filament suits what, and which stick together | Live |

## Agents, terminal and API
| Asked for | State |
|---|---|
| Everything Bambuly does is open to agents over MCP: 125 tools, with names, search and health for each connection | Live |
| The terminal and MCP offer the same | Live: one list behind both, `studio3d use`, and plain web calls at `/api/v1` with the same list |
| The same rules for every address: sign-in, rights, plain errors | Live. A wrong kind of request gets a clear answer |
| All of it in Rust, no Python | Live: the Python code is deleted. Only the few lines that run inside Blender are Python, because Blender takes nothing else |

## Accounts, settings and care
| Asked for | State |
|---|---|
| Sign-in, admin, sign-up switch, roles and rights, own things for each person, rows protected in the database | Live |
| Settings in sections, People and Connections of their own, key tests with links to the key pages | Live |
| Notifications of 17 kinds, per device, quiet hours | Live, seen on an iPhone |
| An activity log without private things, and reports from the app and from agents, seen first and cleaned | Live |
| Version check, Update button, one off switch; current and next version in Settings; What's new by version | Live. Try it: an update that fails and goes back |
| Nightly backups and restore; safe restarts; works at home without internet | Live |
| Print knowledge with sources, kept in AKB, updated without a new version | Live. Try it: a real knowledge update |
| What to do when a print goes wrong, with what helped before, and care for each printer with what is due | Built |
| Updates at a set hour | Later, offered and not chosen |

## Website and project
| Asked for | State |
|---|---|
| Name, logo, icons, sharing picture, README, one public repository and image | Live. Open: the sharing picture on GitHub, which only the owner can upload |
| Public site with a tour, pictures, install, What's new by version and a call to join | Live |
| Forms for ideas and problems on GitHub | Live |
| The site shows filament, best settings, roles and reports too | Live |
| Hosted service, sharing with chosen people, a community | Later |
