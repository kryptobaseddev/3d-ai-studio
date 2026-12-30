# Updates

Settings, Updates (admins only) shows which version runs and if there is a newer one. A dot on the settings button says the same.

A Docker container can't be changed from inside: it is replaced by a new one made from the new image. The data is in a volume outside it and stays.

## Looking for a newer version

The image carries `/app/version.json`: the commit it was built from and when. Every six hours, and when an admin presses Check now, the app asks
GHCR what the tag in `STUDIO3D_IMAGE` points at. It sends nothing about you and needs no account. A newer version is another commit, built later.
Without that file, as when the app runs from a folder, there is nothing to compare and the card isn't shown.

## The Update button

Whoever controls Docker controls the whole machine, and Bambuly can be on the public internet. So Bambuly never gets the Docker socket. A second
container has it, `bambuly-updater` in `compose.nas.yaml`, off until you turn it on:

1. Put `COMPOSE_PROFILES=updates` in `.env`.
2. `docker compose -f compose.nas.yaml up -d`

| | |
|---|---|
| What reaches it | Bambuly only, through a socket file in a shared volume. It has no network and no port |
| What it can be told | `status`, `fetch` and `install`. Which container, image and folders is set in the compose file, never by who asks |
| What that leaves | Someone who took over Bambuly could install the newest Bambuly. Someone who took over the updater itself would have the machine |

What an update does:

1. Downloads the new image, by its exact digest, while everything keeps running. Checks that there is room for a backup.
2. Waits for prints that are being sent, running or waiting for a yes, for heating you switched on, and for models being made. It then
   stops new ones from starting, so nothing slips in between. You can cancel until here.
3. Stops Bambuly and copies all of `/data` to `bambuly_backups`. The last three copies stay. They hold keys and accounts.
4. Starts the new version with the same settings, and waits up to three minutes for it to be well.
5. If it isn't: removes it, puts the data back as it was, starts the old one, and says so in Settings. What the new one logged is in `failed.log`, beside the copies.

If the power goes off in the middle, the updater finishes or goes back when it starts again.

**What it doesn't do:** it replaces the image, not the compose file. When a release needs a new setting there, change the file and run `up -d`. The updater itself
is also only renewed by `up -d`.

**Leave Docker Compose alone while it updates.** Afterwards `up -d` may recreate the container once more, with the same new version.

**Don't pin the image to a digest** (`…@sha256:…`) in the compose file. The next `up -d` would start that old version on data a newer one has changed.
Pinning to a tag such as `sha-859e52a` is fine, and means you stay there. `pull_policy: never` is fine too: the local tag moves only when an update worked.

## Going back by hand

The version before stays on the machine as `ghcr.io/kryptobaseddev/bambuly:previous`. Newer versions may have changed the data, so go back with the copy from before:

```bash
docker compose -f compose.nas.yaml stop
docker run --rm -v bambuly_backups:/b alpine ls -l /b                     # before-<time>.tar.gz, newest last
docker run --rm -v bambuly_data:/data -v bambuly_backups:/b alpine sh -c 'cd /data && find . -mindepth 1 -delete && tar xzpf /b/before-<time>.tar.gz'
BAMBULY_VERSION=previous docker compose -f compose.nas.yaml up -d
```

What was made after that copy is lost.

## For developers

The helper is `rust/updater`, in the same image. The app's side is `harness/studio3d/app/features/updates.py`. Something new that must not be cut off by an
update belongs in `waiting_for` there. There is no private route and no tool for installing, only for asking which version runs.

`tests/test_updates.py` has the app's side. `tests/test_updater.py` runs the helper against real containers and needs Docker. `UPDATE_CONTAINER`, `UPDATE_KEEP`,
`UPDATE_WAIT` (seconds) and `DOCKER_SOCKET` change what their names say.
