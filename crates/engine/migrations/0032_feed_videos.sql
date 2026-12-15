-- Abonnements vidéo par flux (phase 9, étape 3, SPEC §7.23, 2026-12-15).

-- Ce que prend un flux : les fichiers joints de ses éléments (`files`, comme avant), ou
-- une vidéo par élément, son lien confié à yt-dlp (`videos`).
ALTER TABLE projects ADD COLUMN feed_mode TEXT NOT NULL DEFAULT 'files' CHECK (feed_mode IN ('files', 'videos'));
-- Vidéos : plafond de qualité (lignes de l'image, ou son seul) ; NULL : la meilleure.
ALTER TABLE projects ADD COLUMN video_quality TEXT CHECK (video_quality IS NULL OR video_quality IN ('1080', '720', '480', 'audio'));
-- Vidéos : langues des sous-titres, séparées par des virgules ; NULL : aucune.
ALTER TABLE projects ADD COLUMN video_subtitles TEXT;
-- Vidéos : expression cherchée dans le titre de l'élément ; NULL : toutes.
ALTER TABLE projects ADD COLUMN title_filter TEXT;
-- Titre du flux lu à la dernière lecture réussie (garde contre un flux trop large).
ALTER TABLE projects ADD COLUMN feed_title TEXT;
