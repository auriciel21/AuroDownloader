# syntax=docker/dockerfile:1
# AuroDownloader pour serveur et NAS : le moteur seul (aurod), piloté par la page de
# l'accès à distance et par `auro` (SPEC 4.6, phase 8, étape 6c).
#
#   docker build -t aurodownloader .
#   docker compose up -d                (compose.yaml, à adapter)
#   docker exec aurodownloader auro token create telephone
#
# Volumes : /data (base, journaux, certificat, coffre, outils de la vidéo) et /downloads.
# Variables : PUID et PGID (1000), AURO_LISTEN (0.0.0.0:7380, « off » pour couper),
# AURO_HOSTS (noms du serveur acceptés), AURO_VAULT_KEY_FILE (clé du coffre des secrets).

# Mêmes binaires que l'archive pour serveur : statiques (musl, allocateur mimalloc), faits
# par packaging/linux/archive.sh pour l'architecture de la machine qui construit.
FROM rust:1-bookworm AS build
RUN apt-get update \
  && apt-get install -y --no-install-recommends musl-tools cmake \
  && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
# Chaîne de rust-toolchain.toml (stable), installée nommément (rustup ne le fait plus
# toujours de lui-même), avec la cible musl de la machine.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    target="$(uname -m)-unknown-linux-musl" \
  && rustup toolchain install stable --profile minimal --target "$target" \
  && sh packaging/linux/archive.sh "$target" /out \
  && mkdir /out/x \
  && tar xzf /out/*.tar.gz -C /out/x --strip-components=1

# Debian (glibc) : le yt-dlp que le moteur télécharge sur demande pour la vidéo est un
# binaire glibc ; certificats racines du système pour HTTPS ; tini pour les signaux.
FROM debian:stable-slim
RUN apt-get update \
  && apt-get install -y --no-install-recommends ca-certificates tini \
  && rm -rf /var/lib/apt/lists/*
COPY --from=build /out/x/aurod /usr/local/bin/aurod
COPY --from=build /out/x/auro /usr/local/libexec/aurodownloader/auro
COPY --from=build /out/x/LICENSE /usr/share/doc/aurodownloader/LICENSE
COPY packaging/docker/auro /usr/local/bin/auro
COPY packaging/docker/entrypoint.sh /usr/local/bin/auro-entrypoint
# /data et /downloads à root : un volume neuf en prend le propriétaire, et le démarrage le
# rend à PUID:PGID (un volume à 1000 ne serait pas rendu à un autre PUID).
RUN chmod 755 /usr/local/bin/auro /usr/local/bin/auro-entrypoint \
  && mkdir -p /data /downloads

# Base et journaux : /data/aurodownloader ; point d'accès local :
# /run/auro/aurodownloader/aurod.sock (paths.rs) ; aurod à côté de la CLI : AURO_DAEMON.
ENV HOME=/data \
    XDG_DATA_HOME=/data \
    XDG_RUNTIME_DIR=/run/auro \
    AURO_DAEMON=/usr/local/bin/aurod \
    PUID=1000 \
    PGID=1000 \
    AURO_LISTEN=0.0.0.0:7380 \
    AURO_HOSTS=
VOLUME ["/data", "/downloads"]
# `docker exec … auro add <adresse>` sans -o télécharge dans le dossier courant : celui-ci.
WORKDIR /downloads
EXPOSE 7380
HEALTHCHECK --interval=30s --timeout=10s --start-period=30s --start-interval=2s \
  CMD ["auro", "--no-start", "remote", "status"]
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/auro-entrypoint"]
