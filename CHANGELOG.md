# What's new

Every version of Bambuly, newest first. The app shows this list under Settings, Help, What's new. How to add to it: docs/UPDATES.md.

## 2027-01-02 20:57 Set up a printer or a filament with one button
- New: **Optimize.** Press it on a printer, a loaded slot or a spool. Bambuly makes one small test print after another, follows it, asks what came out and sets what follows from it: temperature, flow, speed, strings, first layer, exact size and overhangs. You can stop and go on days later. Each test still waits for your yes.
- New: **What was measured is kept** for that filament on that printer, and every later print uses it by itself. Undo the last one or forget all of it on the same page.
- New: **Ten printers**: H3C, A1, A1 mini, A2L, P1P, P1S, P2S, X1C, H2S and P3C. Starting a print from Bambuly works on the H3C and A1. For the others you save the file and print it yourself.
- New: **Problems in the print guide**: 31 things that go wrong and what to try first. Say what helped, and Bambuly remembers it.
- New: **Care on each printer**: what to clean, check and grease, how often, and what is due.
- New: The print guide also has each printer with its limits, and what its parts are called.
- New: Agents can do all of this too, apart from making a printer measure itself.

## 2027-01-02 20:30 Hinges and latches tested before you print
- New: **Agents and the chat can test a hinge, snap or latch before it is printed.** They open and close it 10,000 times on paper, on 2,000 slightly different pretend prints, and say what breaks first, where, and which size fixes it. It uses no AI and takes about a second. It is an estimate, so print a small test piece first.
- New: **They can swing a lid open** and find where it would hit, rub or catch.
- New: **The print guide has hinges, snaps and latches**: M3 screws as hinge pins, gaps for hinges that print in place, sizes for clips and spring latches, and which way to print them.

## 2027-01-02 20:27 A brim that peels off, and fewer supports
- New: **A brim that touches the part only at small points.** It holds tall parts to the plate like a normal brim, and peels off like a snap-off fin. Tall parts on a small foot get it by themselves, and choosing Outer only under Brim type gives it to any model. To get the solid brim back, turn off "Brim that peels off" in the print settings, with the snap-off fins.
- Fixed: **No supports where none are needed.** Roofs of screw holes, notches and other short bridges print fine through the air, and so do tiny lips. They no longer get fins or Bambu's own supports.
- Fixed: **A design keeps its own settings beside other models.** When you add one to a plate that already has models, such as the pen case with its 4 walls and no supports, it now brings them along.

## 2027-01-02 19:59 No fins stuck in screw holes
- Fixed: **Snap-off fins in screw holes and nut pockets.** When a hole went right through a part, such as a hinge, Bambuly could put a fin inside it that nobody could get out again. Those holes now stay empty.

## 2027-01-02 19:50 Find every chat again
- Fixed: **Chats are easy to recognize.** A chat was listed under your first words or the first file you added, so it could be called "part-3.stl". It now has its model's name, with your first words below it.
- New: **All your chats in one list**, with search. Open it from Home, from a chat, or with the clock button in the chat beside any page. Nothing is removed from it by itself, and restarts and updates don't touch it.
- New: **Rename a chat and its model**, in that list or by asking in the chat. Prints you already made keep their own names.
- Better: The chat and other agents follow rules for naming models: two to four plain words for what the thing is, like "Travel pen case", and the same name from version to version.

## 2027-01-02 07:23 See what Claude and Meshy cost
- New: **Costs** shows what you spend with Claude, in dollars, and with Meshy, in credits. See any month day by day, by chat and by kind, and open every single cost for its model and tokens. An admin can also see what everyone together spent.
- New: **The coins under a chat** show what that chat has cost so far.
- New: **Your own menu at the top right** replaces the gear: Costs with this month's sum, Settings, and Sign out.
- New: Agents can look up your costs too.
- New: What your chats cost before this version is included, as one sum for each chat. Claude doesn't say what a call cost, so dollars are estimated from its list prices.

## 2027-01-02 05:30 Clearer settings in the chat
- Fixed: **Choices in models from the chat can be read again.** Dropdowns and choice buttons, in the chat and beside the model, had no text, and picking one did nothing. Models you already have are fixed too.
- Better: **The model stays in view while you change it.** Only the settings scroll, on computers and phones, and Print stays at hand below them.
- New: **Undo changes** puts the settings you moved back to what they were, and the card in the chat says when the model is still updating.
- Better: Sliders show how far along they are, a number of things has a minus and a plus button, and counts no longer say "mm".

## 2027-01-02 03:40 Print a file that is already sliced
- New: **Open a .gcode.3mf and print it as it is**, from Bambu Studio or OrcaSlicer. Bambuly shows its picture, time and filament, lets you pick the slot for each color, and asks for your yes like any other print. Agents and the terminal can add one too. These always wait for your yes, also when an agent may start prints by itself.
- New: A file for another printer or nozzle size, or one that is damaged, is refused and you are told why. If a file has several plates, you pick one.

## 2027-01-02 03:20 Snap joints without stuck fins
- Fixed: When a model cut with snap pins was printed lying down, Bambuly stood a snap-off fin inside the hole for the pin, where nobody could reach it. Such narrow holes are left free now.
- Better: Snap pins are turned so that fins reach both halves of the pin, whichever way you cut.

## 2027-01-01 22:30 Large templates behave the same everywhere
- Fixed: A template with very many steps could work on a slow computer and be refused on a fast one, or the other way round. Now the limit counts the same everywhere.

## 2027-01-01 21:30 Bambuly runs without Python
- Better: **Bambuly's engine is now all Rust.** The older Python code is gone, and the download is smaller. Your prints, models, filament and settings stay as they are.
- New: **The terminal can do everything an agent can.** `studio3d use` lists every tool, explains it and runs it. Prints and paid steps still wait for your yes.
- New: **Plain web calls for scripts and home automation**, with an agent's key: see `/api/v1`. They follow the same rules as agents.
- New: Agents can also find the best side to lay a model file on, draw it from any side, write it as STEP, go back to an earlier version of a design, and check whether the app is missing anything.
- Better: Setting up Blender no longer needs anything else on the computer.
- Better: When a file you name isn't there, every command says which one.
- Better: If you run Bambuly without Docker, you now build it with Rust (see the README). An agent that started `mcp/server.py` starts `bin/studio3d mcp` instead.

## 2027-01-01 17:10 More of Bambu Studio on the build plate
- New: **Settings for one model.** Give one model on a plate its own walls, infill, supports and more, while the rest keep the usual ones.
- New: **Paint supports and seams.** Show where supports should go, where they never should, and where the seam belongs.
- New: **Leave one out.** When one model fails during a print, stop only that one and let the rest finish. Agents can do it too, and the chat asks you first.
- New: Pick several models at once to move, copy, set or remove them. See inside a model, measure between two points, and paint through thin walls.
- New: **Joints when you cut a model.** Snap pins that click together, or a dovetail that slides, beside the loose pegs.
- New: **Several plates for one thing.** Add more plates, move models between them, and Arrange starts a new plate when one is full. A file with several plates opens as several plates.
- New: **Layer heights that follow the shape.** Thin layers where a model is round, thick ones on straight walls, or both. Find it in a model's settings on the plate.
- New: **Snap-off fins on build plates and in prints with several colors.** Each model that hangs over gets its own. Where fins don't fit, only that model gets Bambu's supports.
- New: **Files on the printer.** Look through the prints, timelapses and recordings on its USB drive or memory card, save them, or delete them.
- New: Fill small gaps in your painting with one tap, and take a model's parts apart to see how they fit.
- Better: Print settings are at hand when you get a plate ready.
- Fixed: Programs that ask the app in a wrong way get a clear answer instead of a web page.

## 2027-01-01 16:45 A second slicer, and where the time goes
- New: **OrcaSlicer can slice your A1 prints.** Press Set up under Settings, AI and tools, and Bambuly downloads it and tries it out. Then pick it for a print under More options, or for a whole build plate. Bambu Studio stays the usual one. The H3C follows when a finished OrcaSlicer version works with it.
- New: **A print shows where its time goes**: walls, infill, color changes, moving and more. Agents get it too. Only Bambu Studio tells it, so prints sliced with OrcaSlicer don't show it.
- New: The setting "Flushing between colors". On the A1, half the usual amount made a small test tag in two colors 7 minutes shorter and used 4 g less. Light colors may keep a tint.
- Better: When a model can't be sliced, Bambuly says why in plain words, for example that it lies outside the plate.
- New: Each print says which slicer and version made it.

## 2027-01-01 16:40 Clearer words before you print
- Better: What the check finds on a model, like thin walls or loose pieces, is said in plain words on the print's page.
- Fixed: Bambuly could take half a minute to stop, which held up an update.

## 2026-12-31 23:55 The whole app server runs in Rust
- Better: **Bambuly's own server runs in Rust now**, with everything your agents use. It works the same as before.
- Better: Models the chat shapes itself come out sooner, and when one fails, Claude sees which line went wrong and can fix it.
- Fixed: In those models, letters like O and A keep their holes, and a shape turned only part of the way has proper ends.
- Better: iPhone photos (HEIC) open without extra software.

## 2026-12-31 21:40 The terminal commands run in Rust
- Better: **Every `studio3d` command starts at once.** They all moved to Rust, and none was dropped.
- New: `studio3d history` shows the earlier versions of a design you made in the terminal, and `--back 2` goes back to one.
- Better: When an agent lists your designs, it gets the tool, settings, size, colors, grams and print time of each. So it can answer "which of these fits in 10 cm?" by itself.

## 2026-12-31 21:20 Checking a model really slices it
- Fixed: When an agent checked a model and asked for a real slice, the slice always failed and a good model was called not ready. It now slices with Bambu Studio and gives the print time and the grams.
- Fixed: Those checks measured every model against a 256 mm plate. They now use the plate of your own printer, or of the one the agent names.

## 2026-12-31 19:17 The build plate and designs run in Rust
- Better: **The build plate answers faster.** When the chat or an agent works on a plate, painting, arranging and its picture take a third of the time or less.
- Better: Making designs, saving and sharing templates and adding models to the Library run in Rust now. They work the same as before.
- Better: What Claude does in the chat, like building, measuring and getting a print ready, runs in Rust too. It works the same as before.
- Better: When a model can't be cut because it isn't a closed shape, Bambuly says so and what to do.

## 2026-12-31 17:09 Following printers and the Library run in Rust
- Fixed: A backup could fail, or a filament update get lost, when both happened at the same moment.
- Better: Following your printers, keeping notices and the Library's records run in Rust now. They work the same as before.

## 2026-12-31 16:28 Prints are made ready in Rust
- Better: Getting a model ready to print, from turning it to slicing it, runs in Rust now. Prints come out the same as before.
- Better: If the snap-off supports can't be drawn, Bambu's own supports come on by themselves.
- Better: What your phone hears about a print is decided in Rust now. You get the same notices as before.
- Fixed: A small 3MF that uses the same part a great many times could use up the computer's memory. Bambuly now says the file is too large.

## 2026-12-31 15:30 Updates on a busy computer
- Fixed: **An update could be reported as failed while it was still going on.** Bambuly gave up when its update helper needed more than a few seconds to answer. It is patient now, and nothing else can start until the update is through.
- New: The activity log says at which step an update stopped.

## 2026-12-31 13:56 Models open faster and at the right size
- Better: **Opening big models.** STL, 3MF, OBJ, PLY and GLB files open about three to five times faster.
- Fixed: A 3MF saved in inches or centimeters came in at the wrong size. Support blockers and other helper parts of a 3MF were printed as if they belonged to the model.
- Better: Snap-off supports and mending models with holes run in Rust now. Very detailed models get their supports a little sooner.
- Better: The chat connects to your own Blender and to Meshy's tools sooner.
- Better: Files you add to a chat, links you paste, yes or no questions, templates and the files of a new design are handled in Rust now. They work as before.

## 2026-12-31 12:50 The design tools run in Rust
- Fixed: **Emoji and other signs in lettering.** A sign that a lettering style can't write was printed as a box. Now you're told, so you can leave it out or pick another style.
- Fixed: A picture made of only tiny pieces stopped the keychain, magnet and cookie cutter tools with an error. Gray pictures with 16-bit color came out blank. The listing text tool stopped with an error when the item's name had no letters.
- Better: Checking two versions of a very detailed model against each other uses all of the computer's cores.
- Fixed: **Hollowing a big model with thin walls.** The walls could come out with holes in them. The mold maker now always puts its air vent at the highest spot away from the pour hole.
- Better: All 96 design tools run in Rust now, the ones that change your own model and the words and pictures editor among them. They make the same models as before.

## 2026-12-31 10:03 Shapes are measured and mended in Rust
- Better: **Working with a model in the chat.** Checking, mending and drawing a model runs in Rust now, and most of it is faster.
- Fixed: A model with gaps too big to close now says so. Sometimes only crumbs of it came back.

## 2026-12-31 08:50 Agents can prepare a report
- New: **Your agent can prepare a report.** Let it write up a problem or an idea for you. It waits under Report a problem or idea, where you read it, change it and decide. Only you can open it on GitHub. This is off for every agent until you turn on "Prepare reports for me" under Settings, Connections.

## 2026-12-31 08:40 Bambuly learns, and so does yours
- New: **Print knowledge renews itself.** New temperatures, settings and tips reach your Bambuly without an app update or a restart. Settings, System shows which version you have, and has a switch to turn it off.
- New: **Your own print settings.** When something worked on your printer, tell the chat to keep it. Every later print it fits uses it by itself, before what Bambuly picks.
- New: **Notes.** Claude can keep longer notes for you, such as how you dry a spool, and looks there first when you ask.
- Better: **What Bambuly remembers.** You can now add to it and correct it yourself, under Settings, AI and tools. Everyone's is kept apart from everyone else's.
- New: Other agents you connected can read and add to it, too.

## 2026-12-31 08:20 Newer numbers from SUNLU and ELEGOO
- Better: **Filament settings.** Temperatures for SUNLU and ELEGOO follow the makers' newest sheets, and for many SUNLU types the speed too. ELEGOO PETG, RAPID PETG and PLA-CF now use a hotter range.
- Better: **Drying.** Nearly every SUNLU and ELEGOO filament now says how warm and how long.
- New: ELEGOO PLA Translucent, SUNLU Anti-string PLA and SUNLU PLA Lite have settings of their own.

## 2026-12-31 08:10 Models get ready in Rust
- Better: **Getting ready to print.** Colors, print direction, slicing and the model check now run in Rust, and most of it is faster.
- Fixed: Long parts lie flat on the plate. Some were tilted by a fraction of a degree.
- Fixed: The A1 shows how many color changes a print has. It always said 0.
- Better: Very round, finely detailed models get ready in a few seconds and need far less memory.
- Fixed: The model check repairs a few more broken files.

## 2026-12-31 08:05 Roles, and a page for each person
- New: **Roles.** Settings, People has Maker, Designer and Guest. Change what each may do, or make your own. A change counts at once for everyone with that role.
- New: **Finer permissions.** Filament, saved print settings, sharing in the Library and connecting agents can each be allowed by themselves, on top of someone's role.
- New: **A page for each person.** Their role, where they are signed in, with a button to sign them out, and a link to choose a new password.
- New: Search people, or show only one role, the blocked ones or those without a password.
- New: Choose the role new people start with.
- Better: Everyone keeps what they could do before. Whoever has exactly what a role allows, now has that role.

## 2026-12-31 07:50 Report a problem, share an idea
- New: **Report a problem, share an idea.** Do it under Settings, Help, from the Activity page, or from a page that didn't work. Bambuly can add details such as its version, your printer's model and recent error codes. You see and can change every word before GitHub opens, and you can leave the details out. It also warns you when your text seems to hold something private, such as an access code.
- Fixed: On a device that more than one person uses, the next person no longer sees the lists of the one before for a moment.

## 2026-12-31 07:45 See what is connected, and if it is used
- New: **Connections.** One list of everything that can use Bambuly as you: your agents, and the browsers and phones you are signed in on. Search it, filter it, give each one a name, and see its ID, when it was last used and how often. It tells apart what is in use, what only connected, and what was never used.
- New: **Check the connection.** Open an agent and Bambuly checks its address, its key or sign-in and its tools, then waits for the agent to call.
- New: Steps for connecting Codex, VS Code, Antigravity and Kimi Code, beside Claude, Claude Code and Cursor.
- Better: **Bambuly MCP.** Bambuly now gives this name to agents that connect. Claude may still fill in another one when you add it, and the steps say where to change that. Agents that are connected already keep working.
- Better: Where you are signed in has moved from Devices to Connections.

## 2026-12-31 07:40 Settings that suit your model
- New: **Picked for this model.** Bambuly looks at the shape and sets what suits it, such as finer walls for small letters, slim supports under a flat part, or more walls when you choose Strong. Each has a switch and says why. What you set yourself always stays.
- New: **Ideas.** Some prints come with a tip you can take up with one press, such as a hollow inside when nobody leans on it.
- New: **Help me choose.** Say what a thing is for and Bambuly names the filament that suits it, first from the spools you have and where they are.
- New: **Print guide.** What each filament is good at, which ones stick together, and which settings and tricks are worth it, with where that comes from. Open Filament, then Guide.
- New: The chat and other agents know all of this too, and tell you when a spool in storage suits better than the one that is loaded.
- Better: **Strong** prints use 6 walls with a lighter inside. By the slicer's estimate that is quicker and uses less filament.

## 2026-12-31 07:36 A second lock on what is yours
- Better: **Your things stay yours.** The databases with chats, what Claude remembers, notifications and the Library now check for themselves whose they are, on top of the checks the app already made.

## 2026-12-31 07:32 Filament keeps track of itself
- New: **Edit any spool.** Every spool has an Edit button, in a printer or in storage. Adding details to an unnamed spool in a printer puts it on your list.
- New: **Stock.** Identical spools stand together with a count: in a printer, opened and unopened. Plus and minus change how many unopened ones you have.
- New: **Swaps are followed.** When a spool comes out, Bambuly keeps how much is left and asks where it went. When one goes in, it works out which it is if only one fits, and you can correct it.
- New: **No print is forgotten.** Filament used from a slot without a named spool comes off as soon as you name it. This includes the last week's prints.
- New: **Common storage places** to pick with one tap, and an exact spot if you want one.
- New: Each spool shows its history. A spool added by mistake can be deleted.

## 2026-12-31 07:20 Settings in sections
- Better: **Settings.** No more long list. It has sections: Account, Notifications, Devices, AI and tools, Connections, People, System and Help. On a phone you see them all at once, and switch between them with tabs at the top. On a computer they stand beside what you have open.
- Better: **Notifications.** Everything about them is in one place: what you want to hear about, your quiet hours, and what was sent in the last 30 days.
- Better: Updates, backups and storage are under System. Agents are under Connections. Activity and What's new are under Help.

## 2026-12-31 07:00 More notifications, and you choose which
- New: **Choose your notifications.** Hear when a print starts, finishes its first layer, is part of the way or almost done, when a printer can't be reached, when filament is low or damp, when an answer is ready or something waits for your yes, and about new sign-ins to your account. Admins can hear about failed backups and updates. Open Settings, Notifications, Choose which.
- New: **For each device.** Any device can leave out some of what you hear about. You can also leave out a printer.
- New: **Quiet hours.** Nothing is sent then, except urgent ones if you want.
- New: **What was sent.** The page lists your notifications of the last 30 days.
- Better: If you had notifications on, you keep the ones you had. Nothing new comes until you turn it on.
- Better: Switches stand in one line, with the help button beside the name.
- Fixed: Settings no longer scrolls sideways on a small phone when a folder has a long name.

## 2026-12-31 06:45 What's new, one version at a time
- Better: **What's new.** Everything that came in one version stands together, and the newest version is always on top.

## 2026-12-31 06:40 Prints that couldn't be sent are in Activity
- Fixed: **Activity.** It now also lists a print that couldn't be sent to the printer, and when Bambuly couldn't read the filament list or count what a print uses.

## 2026-12-31 06:20 No supports where none are needed
- Fixed: **Supports.** Changing a print setting could switch supports on for a design made to print without them, such as the pen case, or after you had turned them off. They now stay off until you turn them on.

## 2026-12-31 04:10 Stops when asked
- Fixed: **Stopping and restarting.** Now and then Bambuly took half a minute to stop for an update or a restored backup, and was then cut off. It stops within seconds.

## 2026-12-31 03:20 A log of what happened
- New: **Activity.** Settings has a list of what went wrong and what happened in the last 30 days, such as errors, printer problems, prints, updates and backups. Each line has a code you can pass on when you ask for help. What it keeps has no names, keys or addresses; this page only adds the names of your printers. An admin also sees other people's errors and alerts, marked "Someone else".
- New: Agents can read the same list, to help find out what is wrong.

## 2026-12-31 03:10 Version numbers
- New: **Version numbers.** Every version has a number, such as 2026.12.79. Settings shows the one you have and the one that is ready to install, with what it brings.
- Better: **What's new.** Each entry says which version it came in, and when.

## 2026-12-31 03:01 Help build Bambuly
- New: **Share an idea or report a problem.** Two short forms on GitHub, linked from the website.
- New: **A guide for helping.** How to contribute, with or without code.

## 2026-12-31 00:10 A website
- New: **A website.** It shows what Bambuly can do, how to install it, and what is new: https://kryptobaseddev.github.io/bambuly/

## 2026-12-30 23:58 Printer controls rebuilt
- Better: **Printer controls.** Saved printers, the controls and starting a print now run in the same Rust engine as the connection. They look and work as before.

## 2026-12-30 23:40 See what changed, in plain words
- New: **What's new.** Every version of Bambuly and what it brought, newest first. When an update is waiting, you can read what it brings before you install it.

## 2026-12-30 21:53 Notifications, nightly backups, and back to where you were
- New: **Notifications.** A phone or computer can tell you when a print finishes, stops early, or has been paused by a problem for two minutes. Turn it on for each device in Settings.
- New: **Nightly backups.** Everything is backed up each night while Bambuly keeps running. An admin can go back to any backup with a button in Settings, and undo that too.
- Better: **Back where you were.** The installed app opens on the page you left, and unfinished work stays on the device for 30 days.
- Better: **Start over.** Templates have a button that puts your changes back to how it began.
- Fixed: **The Print button.** It stays in sight on a phone, and when a print can't start the page says why.
- Fixed: Going from Home or a chat to another page no longer rebuilds the whole screen.

## 2026-12-30 20:37 Updates that wait for less
- Better: **Updates.** Models being made ready, chat answers and heating no longer hold an update up. They carry on afterwards.
- Better: **Library search.** It also says how many matches the other list has, and the start of a word counts first.
- Fixed: A printer command is never sent twice after a dropped connection.
- Fixed: The chat no longer says a step failed when only the connection broke.

## 2026-12-30 18:21 Carries on after a restart
- New: **Works through restarts.** Bambuly can stop or crash at any moment and come back where it was. Chat answers and models being made ready carry on, and heat still goes off in time.
- New: **Opens without the server.** The installed app opens when Bambuly can't be reached, and says why.
- New: **Printer reports.** An admin can save what a printer says as a file, to find out what is wrong with a connection.
- Better: **Setting up.** One compose file is all you need. The Update button is on from the start, and the updater renews itself.
- Better: Running prints no longer hold an update up.
- Better: A new install on the internet can't be claimed by a stranger.
- Better: The connection to printers is rebuilt in Rust.

## 2026-12-30 17:25 Files from your iPhone, and models from other sites
- New: **Search the model sites.** Find lists models from MakerWorld, Printables, Thingiverse, Cults and MyMiniFactory. It uses your Claude key.
- New: **Files from a link.** Paste a link to a model file, and Bambuly brings it in.
- New: **Pen case.** A case for insulin and peptide pens, with your words and logo on the lid and feet for stacking.
- Better: Added files that nobody used are cleared after 30 days, or with a button in Settings.
- Fixed: **STL and 3MF files on an iPhone.** You can pick them everywhere in the app, and add them to a chat.

## 2026-12-30 11:13 Updates from inside the app
- New: **The Update button.** Settings shows when there is a newer version and installs it. It backs up first, and goes back by itself if the new version doesn't start.
- New: Links to Bambuly show a picture in messages and posts.
- Better: My Prints is rebuilt in Rust.
- Fixed: The page that connects an agent says to start again when it was opened by itself, instead of showing an error.

## 2026-12-30 09:19 Accounts, the Library and a new look
- New: **Accounts.** More than one person can use Bambuly, each with their own chats, prints and designs. An admin decides who may use the printers, the chat and Meshy credits.
- New: **The Library.** Your models and templates in one place, private until you share them. Bring in files, folders or a zip at once.
- New: **Claude signs in.** Claude can connect to Bambuly without copying a key.
- New: A new logo, new colors, and light and dark themes.
- Better: Filament records, print settings and finding models are rebuilt in Rust.
- Fixed: The chat's 3D view no longer shrinks into a gray frame.
- Fixed: Color dots no longer cover the name of a model with several colors on the build plate.

## 2026-12-30 08:11 The first Bambuly
- New: **Chat.** Describe a part or add a photo, and get a checked model you can print. It remembers you, and opens beside any page.
- New: **Printers.** Live status, camera and controls for Bambu Lab printers on your network.
- New: **Prints.** Tuned settings, every setting in Bambu Studio, and supports that snap off. A print only starts when you say so.
- New: **Templates.** More than 100 designs to change to your own words, sizes and colors, with 25 fonts. Save and share your own.
- New: **Build plate.** Arrange, cut and paint models by hand.
- New: **Text and images.** Put words and pictures on a finished model.
- New: **Filament.** What is on each spool and in each slot, counted down after every print, with labels and NFC tags.
- New: **Find.** Look for models on other sites and bring them in with their creator and license.
- New: **STEP files.** Download a template for CAD programs.
- New: **Agents.** Other AI agents can use Bambuly over MCP, each with its own key.
