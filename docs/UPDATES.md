# Updates

Settings, Updates (admins only) shows which version runs and if there is a newer one. A dot on the settings button says the same.

A Docker container can't be changed from inside: it is replaced by a new one made from the new image. The data is in a volume outside it and stays.

## Looking for a newer version

The image carries `/app/version.json`: the commit it was built from and when. Every six hours, and when an admin presses Check now, the app asks
GHCR what the tag in `STUDIO3D_IMAGE` points at. It sends nothing about you and needs no account. A newer version is another commit, built later.
`latest`, which `compose.yaml` follows, moves only when something is merged into main: that is a release.
Without that file, as when the app runs from a folder, there is nothing to compare and the card isn't shown.

## The Update button

A running container can't replace itself, so `compose.yaml` starts two from the same image: Bambuly, and a tiny one beside it, `bambuly-updater`, that only
waits for the Update button. There is nothing to set up, and it renews itself after each update.

It is apart from Bambuly for safety. Whoever controls Docker controls the whole machine, and Bambuly can be on the public internet, so Bambuly never gets
those rights.

**By default every install gives the updater the Docker socket.** If you don't want that, put `UPDATER=0` in `.env` and run `docker compose up -d`. Bambuly works the same, and
shows the two commands instead of the button. The same happens where there is no such socket, as with Podman: set `UPDATER=0` there, or `DOCKER_SOCKET` to where it is.

| | |
|---|---|
| What reaches it | Bambuly only, through a socket file in a shared volume. It has no network and no port |
| What it can be told | `status`, `fetch` and `install`. Which container, image and folders is set in the compose file, never by who asks |
| What that leaves | Someone who took over Bambuly could install the newest Bambuly. Someone who took over the updater itself would have the machine |

What an update does:

1. Downloads the new image, by its exact digest, while everything keeps running. Checks that there is room for a backup.
2. Waits only for what can't be picked up again: a print file being sent (until a minute after), the few seconds in which Meshy takes a paid order, a design tool or a plate being worked out, a tool an outside agent
   started, and Blender's download. You can cancel until here. **Running prints are no reason to wait**: the printer does those by itself, and Bambuly picks them up
   again and still counts their filament. Models being made ready and chat answers carry on afterwards too, and heat you switched on still goes off in time.
3. Stops Bambuly and copies all of `/data` to `bambuly_backups`. The last three copies stay. They hold keys and accounts.
4. Starts the new version with the same settings, and waits up to three minutes for it to be well.
5. If it isn't: removes it, puts the data back as it was, starts the old one, and says so in Settings. What the new one logged is in `failed.log`, beside the copies.
6. When all is well, the updater replaces itself the same way: the new one shows that it works before the old one goes.

If the power goes off in the middle, also while the updater replaces itself, it finishes or goes back when it starts again.

**The compose file stays as it is.** An update never needs a change to it. New settings get a default that works without them.

**Leave Docker Compose alone while it updates.** Afterwards `up -d` may recreate the container once more, with the same new version.

**Keep other updaters away.** Don't give these containers Watchtower's label: it would skip the backup, the waiting and the way back.

**Don't pin the image to a digest** (`…@sha256:…`) in the compose file. The next `up -d` would start that old version on data a newer one has changed.
Pinning to a tag such as `sha-859e52a` is fine, and means you stay there. `pull_policy: never` is fine too: the local tag moves only when an update worked.

## Going back by hand

The version before stays on the machine as `ghcr.io/kryptobaseddev/bambuly:previous`. Newer versions may have changed the data, so go back with the copy from before:

```bash
docker compose stop
docker run --rm -v bambuly_backups:/b alpine ls -l /b                     # before-<time>.tar.gz, newest last
docker run --rm -v bambuly_data:/data -v bambuly_backups:/b alpine sh -c 'cd /data && find . -mindepth 1 -delete && tar xzpf /b/before-<time>.tar.gz'
BAMBULY_VERSION=previous docker compose up -d
```

What was made after that copy is lost.

## For developers

**Two promises keep updating a single button.** A new version must run with the compose file of an old one: give every new setting a default in the image or put it in
Settings, and never require a new volume, right or port. And `/app/rust/target/release/studio3d-updater` stays where it is, because everyone's compose file names it.

The helper is `rust/updater`, in the same image. The app's side is `harness/studio3d/app/features/updates.py`. Something new that must not be cut off by an
update belongs in `waiting_for` there. There is no private route and no tool for installing, only for asking which version runs.

`tests/test_updates.py` has the app's side. `tests/test_updater.py` runs the helper against real containers and needs Docker. `UPDATE_CONTAINER`, `UPDATE_KEEP`,
`UPDATE_WAIT` (seconds) and `DOCKER_SOCKET` change what their names say.
