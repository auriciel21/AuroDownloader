#!/bin/sh
# Essai d'une image Docker d'AuroDownloader (SPEC 4.6 et 7.31) : lancée, en bonne santé, CLI
# et jeton dans le conteneur, base rendue à PUID, page servie en TLS, noms acceptés
# (AURO_HOSTS), arrêt propre. Commun au travail `docker` de la CI (image construite à
# chaque envoi) et à la publication (`docker.yml` : l'image essayée avant son envoi).
#
#   sh packaging/docker/essai.sh <image>
#
# Demande docker et curl ; écoute 127.0.0.1:7380 le temps de l'essai (même port des deux
# côtés : l'accès à distance vérifie le port demandé). Rien ne reste après : conteneur et
# dossier temporaire effacés, même en échec.
set -eu

image=${1:?usage : sh packaging/docker/essai.sh <image>}
name="auro-essai-$$"
d=$(mktemp -d)
mkdir -p "$d/dl"

cleanup() {
  docker rm -f "$name" >/dev/null 2>&1 || true
  rm -rf "$d" 2>/dev/null || true
}
trap cleanup EXIT

# /data absent : créé par Docker à root, rendu à PUID par le démarrage.
docker run -d --name "$name" -p 127.0.0.1:7380:7380 \
  -e PUID="$(id -u)" -e PGID="$(id -g)" -e AURO_HOSTS=essai.local \
  -v "$d/data:/data" -v "$d/dl:/downloads" "$image" >/dev/null

s=starting
for _ in $(seq 1 60); do
  s=$(docker inspect -f '{{.State.Health.Status}}' "$name")
  [ "$s" = healthy ] && break
  [ "$(docker inspect -f '{{.State.Running}}' "$name")" = true ] || break
  sleep 2
done
docker logs "$name"
if [ "$s" != healthy ]; then
  echo "essai : conteneur pas en bonne santé ($s)" >&2
  exit 1
fi

docker exec "$name" auro --no-start remote status
docker exec "$name" auro --no-start token create essai --scope read
owner=$(stat -c %u "$d/data/aurodownloader/auro.db")
if [ "$owner" != "$(id -u)" ]; then
  echo "essai : base à l'utilisateur $owner, attendu $(id -u)" >&2
  exit 1
fi

# Page servie en TLS ; noms acceptés : AURO_HOSTS appliqué, un autre refusé.
code() {
  curl -sk --resolve "$1:7380:127.0.0.1" -o /dev/null -w '%{http_code}' "https://$1:7380/"
}
ok=$(code essai.local)
other=$(code autre.local)
if [ "$ok" != 200 ] || [ "$other" != 421 ]; then
  echo "essai : page $ok (attendu 200), autre nom $other (attendu 421)" >&2
  exit 1
fi

docker stop -t 60 "$name" >/dev/null
status=$(docker inspect -f '{{.State.ExitCode}}' "$name")
docker logs "$name" 2>&1 | tail -3
if [ "$status" != 0 ]; then
  echo "essai : arrêt avec le code $status" >&2
  exit 1
fi
echo "essai : image $image conforme"
