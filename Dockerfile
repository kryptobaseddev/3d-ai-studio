# One image: screens, API, MCP endpoint, and Bambu Studio used only as a slicer.
# Bambu Lab ships no ARM Linux build of it. On ARM the image is made without the slicer: everything else works, and
# the last step is done in Bambu Studio on a computer. Apple silicon Macs run the Intel image through Rosetta
# (OrbStack, or Docker Desktop with "Use Rosetta" on), so they do get the slicer.

FROM --platform=$BUILDPLATFORM node:22-slim AS web
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
COPY harness/studio3d/app/brand.json /app/harness/studio3d/app/brand.json
COPY harness/studio3d/plate/ /app/harness/studio3d/plate/
RUN npm run build
# the built server carries its own packages, except the small one that listens
RUN mkdir -p /out/node_modules && cp -rL node_modules/srvx /out/node_modules/ && cp -r dist serve.mjs package.json /out/

FROM node:22-slim AS node

# The Rust part, built for the machine the image is for. Only the finished package goes into the image.
FROM rust:1-slim AS rust
FROM python:3.14 AS native
COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
# cmake builds the library that joins and cuts shapes (rust/shape)
RUN pip install --no-cache-dir "maturin>=1.9,<2" "cmake>=3.28,<5"
WORKDIR /src
COPY rust/ rust/
COPY harness/engine/ harness/engine/
COPY harness/native/ harness/native/
COPY harness/plate-core/ harness/plate-core/
RUN maturin build --release --locked --manifest-path harness/native/Cargo.toml --out /wheels
RUN cargo build --release --locked --manifest-path rust/Cargo.toml

# Bambu Studio 02.09.02.62 (AGPL-3.0, github.com/bambulab/BambuStudio), unpacked by the LinuxServer.io project.
FROM --platform=linux/amd64 linuxserver/bambustudio@sha256:249ce317403dae972aa567d92472ab04dae87e057cfbe62c6d8b262e08ba72c1 AS studio-amd64
FROM ubuntu:26.04 AS studio-arm64
RUN mkdir /opt/bambustudio
FROM studio-${TARGETARCH} AS studio

# Which version this is, for "Update available": the commit and the time, and the number when bin/version.mjs made a version.json for this commit.
# A folder without git gives an empty one.
FROM ubuntu:26.04 AS version
COPY LICENSE .gi[t] version.jso[n] /src/
RUN cd /src && at=$(sed -n 's/^ref: //p' HEAD 2>/dev/null); \
    rev=$( ([ -z "$at" ] && cat HEAD || cat "$at" || sed -n "s| $at$||p" packed-refs) 2>/dev/null | grep -Ex '[0-9a-f]{40}'); \
    if [ -n "$rev" ] && grep -q "\"revision\": \"$rev\"" version.json 2>/dev/null; then cp version.json /version.json; exit; fi; \
    [ -z "$rev" ] && echo '{}' > /version.json || echo "{\"revision\": \"$rev\", \"at\": \"$(date -u +%FT%TZ)\"}" > /version.json

FROM ubuntu:26.04
ARG TARGETARCH
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      python3 python3-venv ca-certificates openssl ffmpeg tini libstdc++6 libatomic1 \
      fontconfig fonts-dejavu-core fonts-dancingscript fonts-comfortaa fonts-lobster fonts-open-sans \
      $([ "$TARGETARCH" = amd64 ] && echo libgtk-3-0t64 libsm6 libxi6 libxfixes3 libxrender1 libxkbcommon0 libwebkit2gtk-4.1-0 libgl1 libegl1 libsecret-1-0 libhwy1t64 \
        libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 libgstreamer-gl1.0-0 libopengl0) \
    && rm -rf /var/lib/apt/lists/*
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=studio /opt/bambustudio /opt/bambustudio
# Its license and where its source is. Change both, and the link in README.md, together with the version above.
COPY docker/BAMBU-STUDIO-LICENSE /opt/bambustudio/LICENSE
COPY docker/BAMBU-STUDIO-SOURCE /opt/bambustudio/SOURCE
WORKDIR /app
COPY harness/requirements.txt harness/requirements.txt
COPY --from=native /wheels /tmp/wheels
RUN python3 -m venv .venv && .venv/bin/pip install --no-cache-dir -r harness/requirements.txt /tmp/wheels/*.whl
# Its own environment: it needs an older mcp package than the app.
RUN python3 -m venv /opt/blender-link && /opt/blender-link/bin/pip install --no-cache-dir mcp-for-blender==2.7.1 \
    && ln -s /opt/blender-link/bin/mcp-for-blender /usr/local/bin/
COPY . .
RUN [ "$TARGETARCH" != amd64 ] || ln -s /app/docker/bambu-studio /usr/local/bin/bambu-studio
COPY --from=web /out web/
COPY --from=native /src/rust/target/release/studio3d /src/rust/target/release/studio3d-engine /src/rust/target/release/studio3d-updater rust/target/release/
COPY --from=version /version.json ./
RUN mkdir -p /data/config /data/work /library/models /library/templates && chown -R ubuntu:ubuntu /data
USER ubuntu
ENV HOME=/home/ubuntu \
    XDG_CONFIG_HOME=/data/config \
    PATH=/app/bin:/usr/local/bin:/usr/bin:/bin \
    PYTHONUNBUFFERED=1 \
    STUDIO3D_APP_OUT=/data/work \
    STUDIO3D_MODELS=/library/models \
    STUDIO3D_TEMPLATES=/library/templates \
    BLENDER_HOST=host.docker.internal \
    STUDIO3D_BAMBU=/usr/local/bin/bambu-studio \
    STUDIO3D_BBL_PROFILES=/opt/bambustudio/resources/profiles/BBL
VOLUME /data
EXPOSE 8765
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s CMD ["/app/rust/target/release/studio3d", "health"]
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["studio3d", "app", "serve", "--host", "0.0.0.0", "--out", "/data/work"]
