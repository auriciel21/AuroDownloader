# Étiquettes OCI de l'image publiée (SPEC 7.31), lues par .github/workflows/docker.yml
# (`source`, bash) : LABELS pour `docker buildx build` (configuration de l'image),
# ANNOTATIONS pour `docker buildx imagetools create` (liste des architectures, que GHCR lit
# pour la description du paquet). Passées en ligne de commande, et non dans le Dockerfile :
# une publication plus ancienne (v0.3.2) se construit avec son propre Dockerfile.
# Demande VERSION, REVISION, GITHUB_SERVER_URL et GITHUB_REPOSITORY.

_source="${GITHUB_SERVER_URL:?}/${GITHUB_REPOSITORY:?}"
_oci=(
  "org.opencontainers.image.title=AuroDownloader"
  "org.opencontainers.image.description=AuroDownloader download manager engine (aurod) for servers and NAS, driven by its remote web page and the auro command line."
  "org.opencontainers.image.source=$_source"
  "org.opencontainers.image.url=$_source"
  "org.opencontainers.image.documentation=$_source/blob/v${VERSION:?}/docs/guide/en/12-command-line.md"
  "org.opencontainers.image.version=$VERSION"
  "org.opencontainers.image.revision=${REVISION:?}"
  "org.opencontainers.image.licenses=GPL-3.0-or-later"
)
LABELS=()
ANNOTATIONS=()
for _item in "${_oci[@]}"; do
  LABELS+=(--label "$_item")
  ANNOTATIONS+=(--annotation "index:$_item")
done
unset _source _oci _item
