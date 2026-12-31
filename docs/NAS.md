# On a NAS, as an app on your phone

[compose.yaml](../compose.yaml) is the only file you need, and nothing in it has to be changed.

- **With the NAS's Docker app** (on UGREEN: Docker, Project, Create): paste the file's text and start it.
- **On the command line:** put the file in a folder and run `docker compose up -d` there.

Open `http://<the NAS's address>:8765` at home and make your account: the first one becomes the admin, and can't be made from the internet. Add others under
Settings, People. From then on, updates are a button under Settings, System.

The Update button is on by default. It comes from a second, tiny container that **holds the Docker socket, which is full control of this machine**. It has no network, and
Bambuly can only tell it to install the newest Bambuly. To leave it out, set `UPDATER=0`. [UPDATES.md](UPDATES.md) has the details.

It needs an Intel or AMD processor, as in the UGREEN DXP4800 Pro and DXP8800 Ultra. Idle it uses about 120 MB of memory, and slicing a big model can take a
few GB for a minute. Run one copy only: two would each have their own account and prints.

Open it by the NAS's address the first time you look for printers: that is how Bambuly, inside Docker, learns which network to look on. Give the NAS and
the printers fixed addresses in your router, so nothing moves.

## Settings, if you want them

Put them in a file called `.env` beside `compose.yaml`, one `NAME=value` on a line, then run `docker compose up -d`.

| Setting | What it is |
|---|---|
| `STUDIO3D_ADMIN` | Your email address. Only it can make the first account, from anywhere, and it is always an admin. Needed when you can only open Bambuly through a proxy |
| `UPDATER` | `0`: no Update button, and nothing gets the Docker socket. Empty: on |
| `STUDIO3D_URL` | The address people use, when it is a name of your own, such as `https://bambuly.example.com`. Claude can connect to it too, see [MCP.md](MCP.md) |
| `STUDIO3D_LAN_IP` | This NAS's own address at home. Only needed to look for printers when you never open Bambuly by that address |
| `DATA_DIR` | A folder for accounts, keys, printers and prints. Empty: the Docker volume `bambuly_data` |
| `MODELS_DIR` | A folder of models to print. Empty: none |
| `TEMPLATES_DIR` | A folder to put `.template` files in. Empty: none |
| `KEEP_DAYS` | Days to keep added zips and downloads nobody used, 30 if empty. `0`: until you press Clear in Settings |
| `BACKUP_DIR` | A folder for the backups made each night and before each update, best on another disk. Empty: the Docker volume `bambuly_backups` |
| `BAMBULY_MEMORY` | The most memory it may use, `3g` if empty. Slicing an 80 mm solid ball (a 3 to 4 hour print) took 1.2 to 1.6 GB, a 150 mm one (14 hours) 5.4 GB. Give `8g` for prints that size |
| `BAMBULY_VERSION` | `latest` if empty: each release. `sha-…` or a version such as `1.0.0` to stay on one |
| `DOCKER_SOCKET` | Where Docker listens, when it isn't `/var/run/docker.sock`, as with rootless Docker |
| `APP_PORT` | Another port than 8765 |
| `APP_BIND` | `127.0.0.1`: only this machine can open it. Empty: your home network can, after signing in |

## Behind Nginx Proxy Manager

When the proxy runs in Docker on the same machine, add this to `.env` too. The proxy then reaches Bambuly inside Docker, and nothing is opened on the NAS itself:

```
PROXY=true
PROXY_NETWORK=npm_default
APP_BIND=127.0.0.1
STUDIO3D_PROXIES=172.16.0.0/12,192.168.0.0/16
```

`STUDIO3D_PROXIES` is where the proxy is: only from there is the visitor's address believed. `docker network inspect npm_default` shows a narrower range to use.

In Nginx Proxy Manager, add a proxy host to `http`, `bambuly`, port `8765`, with your certificate, Force SSL and Websockets on, and
under Advanced:
```
client_max_body_size 210m;
proxy_buffering off;
proxy_read_timeout 3600s;
proxy_send_timeout 3600s;
```

## Coming from an older compose file

Nothing in your data changes, only the file that starts it. Never add `-v` to `down`: that deletes the data.

- **From `compose.nas.yaml`:** run `docker compose -f compose.nas.yaml down`, put `compose.yaml` in its place, add the four lines above to `.env`, and run
  `docker compose up -d`. It finds the same volume, `bambuly_data`.
- **From the first `compose.yaml`**, which built Bambuly itself: run `docker compose down`. `docker volume ls` shows the old volume, such as `3d-ai-studio_data`. Put
  `DATA_VOLUME=3d-ai-studio_data` in `.env`, and start the new file. A folder set with `APP_DATA` still works.

If Bambuly asks you to make a first account, it is looking at an empty volume. Your data is still in the old one: stop, and set `DATA_VOLUME`.

## Your own folders on the NAS

Settings, System, Storage shows which are connected and how much space is left.

- **Models** (`MODELS_DIR`): put STL, 3MF, OBJ, PLY or GLB files in, folders too. They show up when you choose a file to print. Bambuly
  can only read this folder. Using a model makes a copy, so a print still works after you move the file.
- **Templates** (`TEMPLATES_DIR`): for `.template` files. One folder is enough for both kinds, so this one can stay empty.

Nothing moves into Bambuly by itself. An admin presses Add in the Library and picks from what is new in these folders, for themselves or
for someone else. Folder names become collections. You don't need either folder: Add also takes files, whole folders and zips from the
computer in front of you. Who may see what is decided in Bambuly, never with permissions on the NAS.

- **Data** (`DATA_DIR`): must belong to user 1000: `sudo chown 1000:1000 <folder>`. It holds keys and accounts, so don't share it. The Library is in here too, in
  `config/library` and `config/library.db`: back them up together.

Bambuly runs as user 1000, so the models and templates folders must be readable by everyone or by that user (`chmod -R a+rX <folder>`).
If Settings says one can't be opened, that is why. Make the folders before starting, or Docker makes them itself, owned by root.

## Building it yourself

In a copy of this repository: `docker compose -f compose.yaml -f compose.build.yaml up -d --build`. The first build downloads about 1 GB and needs about 4 GB of
space. There is no Update button then: get the new code and build again. On an ARM processor the build leaves out the slicer, because Bambu Lab has no Bambu Studio
for ARM Linux: change `platform` in both services to `linux/arm64`, and finish prints in Bambu Studio on a computer. The ARM image has not been tried.

## A secure address, so it installs like an app

Phones only install the full app, with offline start and its own window, from an `https://` address they trust. On plain `http://`
it still works in the browser. Two good ways:

- **Tailscale** (simplest, also works away from home, nothing is open to the internet): install it on the NAS and your phone, then
  run `tailscale serve --bg 8765` on the NAS. Set `STUDIO3D_URL=https://<nas-name>.<tailnet>.ts.net` and restart. The same works
  on a Mac with `APP_BIND=127.0.0.1`: then nothing else on your home network can open it, only your own devices.
- **Your own domain** with a reverse proxy on the NAS that passes the original `Host` header on. Set `STUDIO3D_URL` to that address.

`STUDIO3D_HTTPS=1` makes a certificate by itself, but phones don't trust it and won't install from it.

Don't forward the port from your router to the internet.

## At home when the internet is down

Bambuly on the NAS keeps running and controls the printers without internet. Only the chat, Meshy, model search and updates need it. What usually
breaks is the address: your phone asks the internet where `bambuly.example.com` is. Let your home network answer that itself:

1. In the router, or in a DNS server on the NAS such as AdGuard Home or Pi-hole, add a local DNS record: your Bambuly address, pointing to the
   NAS's own address.
2. Set up a second local DNS server on another device, with the same record. If there is only one and it stops, nothing in the house can look up
   new addresses.
3. Let the router hand out those two and no public one. With a public one such as `1.1.1.1` in the list, devices ask that one now and then and
   leave the house again. Keep the public one until both local servers work.
4. Test it: unplug the internet, then open Bambuly on Wi-Fi. The address, sign-in and certificate are the same, so the installed app just works.

A phone with "Private DNS" or iCloud Private Relay switched on goes around this. Turn that off for your home Wi-Fi. The certificate still needs the
internet to renew, a few times a year.
