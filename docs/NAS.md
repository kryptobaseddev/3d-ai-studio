# On a NAS, as an app on your phone

Written for UGREEN NAS devices (UGOS Pro has a Docker app). **Not yet tried on a real NAS.** The Intel image has been built and
used on a Linux PC. The ARM image has not been built.

## Which kind is yours?

| Processor | `APP_PLATFORM` | What you get |
|---|---|---|
| Intel or AMD | `linux/amd64` | Everything |
| ARM | `linux/arm64` | Everything except the last step. Bambu Lab has no Bambu Studio for ARM Linux, so the app gives you the turned model and the settings, and you finish in Bambu Studio on a computer |

The DXP4800 Pro and DXP8800 Ultra are Intel, so they run everything, slicing included.

## Set it up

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
5. Open the address and make your account **straight away**: the first person to open it becomes the owner.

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
