# AGENTS.md: Bambuly

Read [CLAUDE.md](CLAUDE.md) first. It holds for every agent, whichever model it runs on.

How work gets in:

- `main` is the only shared branch. Work on a branch of your own from `main`, and open a pull request into `main`.
- A merge into `main` is a release: GitHub builds the image `latest`, and every Bambuly offers it as an update. So nothing goes in untested.
- This repository is public. No keys, access codes, email addresses, home addresses, private plans or prints.
- Never run a second Bambuly against a real printer that another one already manages.
- One thread or agent owns an open pull request. Ask it before you change the same files.
