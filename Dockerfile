# One image: screens, API, MCP endpoint, and Bambu Studio used only as a slicer.
# Bambu Lab ships no ARM Linux build, so this is amd64. Apple silicon Macs run it through Rosetta
# (OrbStack, or Docker Desktop with "Use Rosetta" on).

FROM node:22-slim AS web
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
COPY harness/studio3d/app/brand.json /app/harness/studio3d/app/brand.json
RUN npm run build

# Bambu Studio 02.09.02.62 (AGPL-3.0, github.com/bambulab/BambuStudio), unpacked by the LinuxServer.io project.
FROM linuxserver/bambustudio@sha256:249ce317403dae972aa567d92472ab04dae87e057cfbe62c6d8b262e08ba72c1 AS studio

FROM ubuntu:26.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      python3 python3-venv ca-certificates openssl ffmpeg tini \
      libgtk-3-0t64 libwebkit2gtk-4.1-0 libgl1 libegl1 libsecret-1-0 libhwy1t64 \
      libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 libgstreamer-gl1.0-0 \
      fontconfig fonts-dejavu-core fonts-dancingscript fonts-comfortaa fonts-lobster fonts-open-sans \
    && rm -rf /var/lib/apt/lists/*
COPY --from=studio /opt/bambustudio /opt/bambustudio
WORKDIR /app
COPY harness/requirements.txt harness/requirements.txt
RUN python3 -m venv .venv && .venv/bin/pip install --no-cache-dir -r harness/requirements.txt
# Its own environment: it needs an older mcp package than the app.
RUN python3 -m venv /opt/blender-link && /opt/blender-link/bin/pip install --no-cache-dir mcp-for-blender==2.7.1 \
    && ln -s /opt/blender-link/bin/mcp-for-blender /usr/local/bin/
COPY . .
COPY --from=web /app/web/dist web/dist
RUN mkdir -p /data/config /data/work && chown -R ubuntu:ubuntu /data
USER ubuntu
ENV HOME=/home/ubuntu \
    XDG_CONFIG_HOME=/data/config \
    PATH=/app/bin:/usr/local/bin:/usr/bin:/bin \
    PYTHONUNBUFFERED=1 \
    STUDIO3D_APP_OUT=/data/work \
    BLENDER_HOST=host.docker.internal \
    STUDIO3D_BAMBU=/app/docker/bambu-studio \
    STUDIO3D_BBL_PROFILES=/opt/bambustudio/resources/profiles/BBL
VOLUME /data
EXPOSE 8765
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s CMD ["/app/.venv/bin/python", "/app/docker/health.py"]
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["studio3d", "app", "serve", "--host", "0.0.0.0", "--out", "/data/work"]
