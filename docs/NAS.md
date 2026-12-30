# On a NAS, as an app on your phone

Written for UGREEN NAS devices (UGOS Pro has a Docker app). **Not yet tried on a real NAS.** The Intel image has been built and
used on a Linux PC. The ARM image has not been built.

## Which kind is yours?

| Processor | `APP_PLATFORM` | What you get |
|---|---|---|
| Intel or AMD | `linux/amd64` | Everything |
| ARM | `linux/arm64` | Everything except the last step. Bambu Lab has no Bambu Studio for ARM Linux, so the app gives you the turned model and the settings, and you finish in Bambu Studio on a computer |

The DXP4800 Pro and DXP8800 Ultra are Intel, so they run everything, slicing included.

## Behind Nginx Proxy Manager, with the ready-made image

`compose.nas.yaml` runs `ghcr.io/kryptobaseddev/bambuly` and opens nothing on the NAS: only the proxy reaches it. Beside it, put a
`.env` with:

| Setting | What it is |
|---|---|
| `STUDIO3D_URL` | The address people use, such as `https://bambuly.example.com`. Claude can connect to it too, see [MCP.md](MCP.md) |
| `STUDIO3D_ADMIN` | Your email address. Only it can make the first account, and it is always an admin. Set it when strangers can reach the address |
| `STUDIO3D_LAN_IP` | This NAS's own address at home, used to look for printers |
| `STUDIO3D_PROXIES` | The network the proxy is in, from `docker network inspect npm_default`. Only from there is the visitor's address believed |
| `PROXY_NETWORK` | The proxy's Docker network, if it isn't `npm_default` |
| `DATA_DIR` | A folder for accounts, keys, printers and prints. Empty: the Docker volume `bambuly_data` |
| `MODELS_DIR` | A folder of models to print. Empty: none |
| `TEMPLATES_DIR` | A folder to put `.template` files in. Empty: none |
| `KEEP_DAYS` | Days to keep added zips and downloads nobody used, 30 if empty. `0`: until you press Clear in Settings |
| `BAMBULY_MEMORY` | The most memory it may use, `3g` if empty. Slicing an 80 mm solid ball (a 3 to 4 hour print) took 1.2 to 1.6 GB, a 150 mm one (14 hours) 5.4 GB. Give `8g` for prints that size |
| `BAMBULY_VERSION` | `latest` if empty: each release. `edge` for every change, `sha-…` or a version such as `1.0.0` to stay on one |
| `COMPOSE_PROFILES` | `updates` for an Update button in Settings. Read [UPDATES.md](UPDATES.md) first |
| `BACKUP_DIR` | A folder for the copies made before each update. Empty: the Docker volume `bambuly_backups` |

Start it, and update it by hand, with `docker compose -f compose.nas.yaml pull` and `docker compose -f compose.nas.yaml up -d`.

In Nginx Proxy Manager, add a proxy host to `http`, `bambuly`, port `8765`, with your certificate, Force SSL and Websockets on, and
under Advanced:
```
client_max_body_size 210m;
proxy_buffering off;
proxy_read_timeout 3600s;
proxy_send_timeout 3600s;
```

## Your own folders on the NAS

These work the same in `compose.yaml`. Settings, Storage shows which are connected and how much space is left.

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

Run it on one NAS only, next to your other containers (here the DXP4800 Pro). Two copies would each have their own account and
prints. Port 8765 must be free; change `APP_PORT` if not. Idle it uses about 120 MB of memory, and slicing a big model can take
a few GB for a minute. Put `data` on an SSD volume if you have one.

1. Put this repository in a shared folder on the NAS, and copy `.env.example` to `.env`.
2. In `.env` set, with your NAS's own address:
   ```
   APP_BIND=0.0.0.0
   APP_DATA=./data
   APP_PLATFORM=linux/amd64
   STUDIO3D_URL=http://192.168.1.20:8765
   STUDIO3D_LAN_IP=192.168.1.20
   ```
3. Make the data folder writable for the app, which runs as user 1000: `mkdir data && sudo chown 1000:1000 data`
4. Start it: `docker compose up -d --build`. The first build downloads about 1 GB and needs about 4 GB of space.
5. Open the address and make your account **straight away**: the first person to open it becomes the admin. Or set
   `STUDIO3D_ADMIN` to your email address first. Add others under Settings, People.

Everything you make, your printers and your keys are in `data`. Include it in your backups, and keep it private.

**Finding printers** works from inside Docker, by asking each address on the network in `STUDIO3D_LAN_IP`. Give the NAS and the
printers fixed addresses in your router, so nothing moves.

## A secure address, so it installs like an app

Phones only install the full app, with offline start and its own window, from an `https://` address they trust. On plain `http://`
it still works in the browser. Two good ways:

- **Tailscale** (simplest, also works away from home, nothing is open to the internet): install it on the NAS and your phone, then
  run `tailscale serve --bg 8765` on the NAS. Set `STUDIO3D_URL=https://<nas-name>.<tailnet>.ts.net` and restart. The same works
  on a Mac with the app left on `127.0.0.1`: then nothing else on your home network can open it, only your own devices.
- **Your own domain** with a reverse proxy on the NAS that passes the original `Host` header on. Set `STUDIO3D_URL` to that address.

`STUDIO3D_HTTPS=1` makes a certificate by itself, but phones don't trust it and won't install from it.

Don't forward the port from your router to the internet.

## At home when the internet is down

Bambuly on the NAS keeps running and controls the printers without internet. Only the chat, Meshy, model search and updates need it. What usually
breaks is the address: your phone asks the internet where `bambuly.example.com` is. Let your home network answer that itself:

1. In the router, or in a DNS server on the NAS such as AdGuard Home or Pi-hole, add a local DNS record: your Bambuly address, pointing to the
   NAS's own address.
2. Let the router hand out only that DNS server. With a second one such as `1.1.1.1`, devices ask that one now and then and leave the house again.
3. Test it: unplug the internet, then open Bambuly on Wi-Fi. The address, sign-in and certificate are the same, so the installed app just works.

A phone with "Private DNS" or iCloud Private Relay switched on goes around this. Turn that off for your home Wi-Fi. The certificate still needs the
internet to renew, a few times a year.
