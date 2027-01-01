# Help build Bambuly

Bambuly is open source, and people build it together in the open. You don't need to write code to help.

## Without code

- **[Share an idea](https://github.com/kryptobaseddev/bambuly/issues/new?template=idea.yml).** Say what you want to do and what gets in the way now.
- **[Report a problem](https://github.com/kryptobaseddev/bambuly/issues/new?template=problem.yml).** Say what happened and what you expected.
- **Try it on your printer.** Bambuly works with the H3C and A1, but the A1 has so far only been simulated. Print something small first, and tell us how it went.
  Got another Bambu Lab printer? Say so in an idea.
- **Make the words better.** If something in the app or a guide is hard to understand, report it or change it.

You need a free GitHub account. Everything you write there is public, so leave out access codes, passwords, keys, serial numbers, IP addresses and
private models.

**Found a security problem?** Please don't describe it in an issue, a pull request or anywhere else in public. [Report it privately](https://github.com/kryptobaseddev/bambuly/security/advisories/new) instead: only the people who run the project see it.

## With code

You need Git, [Rust](https://rustup.rs), cmake, a C++ compiler, and Node 22.18 or newer. For slicing you also need Bambu Studio.

```bash
git clone https://github.com/kryptobaseddev/bambuly.git && cd bambuly
cargo build --release --manifest-path rust/Cargo.toml
cd web && npm ci && npm run build && cd ..
./bin/studio3d app serve
```

Open http://localhost:8765. After you change a screen, run `npm run build` in `web` again; after the engine, `cargo build`.
Don't connect it to a printer that another Bambuly already manages.

Run the tests for what you changed, such as:

```bash
(cd rust && cargo build --profile tests --bins --example engine)
node --test tests/models.test.mjs
```

Use `tests/*.test.mjs` to run them all. Tests that need something you don't have, such as Docker or Bambu Studio, are skipped. [More about the tests](docs/APP.md#tests).

[docs/APP.md](docs/APP.md) shows how the parts fit and how to add to them. [CLAUDE.md](CLAUDE.md) says where everything is, for people and for coding agents.

## Your pull request

- For something big, share the idea first, so nobody does the work twice.
- Start a branch from `main`, and keep to one change. A merge into `main` is a release that every Bambuly offers as an update, so test it first.
- Say what changed, why, and what you tried. Add a picture when a screen looks different.
- Add or change a test when something works differently.
- If people will notice the change, add it to the top of [CHANGELOG.md](CHANGELOG.md), in plain words. The time is UTC. Never write a version number.

```
## 2026-12-30 21:53 A few words about this version
- New: **Its name.** What you can do now.
- Better: What works better than before.
- Fixed: What went wrong, and no longer does.
```

## Rules that matter

- **A person says yes.** Nothing that costs money and no print may start without a person's yes, or a switch that person turned on. Never give an agent a way around it.
- **Facts, not code, from GPL and AGPL projects.** Bambuly is MIT. You may learn how a printer behaves from Bambu Studio, Bambuddy or bambu-printer-mcp, but never copy their code.
- **Nothing private.** No keys, access codes, serial numbers, addresses, or anyone's private prints, also not in tests and pictures.

What you add is shared under the [MIT license](LICENSE), like the rest of the code.
