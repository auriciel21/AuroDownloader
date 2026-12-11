-- HLS par le moteur (SPEC 7.17, décisions de l'utilisateur du 2026-12-11) : avancement d'un
-- flux HLS dont le moteur télécharge lui-même les morceaux, écrits dans l'ordre à la suite
-- de son `.part`. `pieces_done` : morceaux écrits et vidés sur disque (en-tête `#EXT-X-MAP`
-- compris) ; `pieces_bytes` : longueur du `.part` après eux ; `pieces_key` : empreinte de
-- la liste (noms et plages de ses morceaux), qui doit rester la même d'une résolution à
-- l'autre. NULL : flux direct, sous-titre, ou flux que yt-dlp télécharge.
ALTER TABLE media_streams ADD COLUMN pieces_done INTEGER;
ALTER TABLE media_streams ADD COLUMN pieces_bytes INTEGER;
ALTER TABLE media_streams ADD COLUMN pieces_key TEXT;
