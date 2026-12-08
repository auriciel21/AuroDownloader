-- Titre d'une vidéo donné à l'ajout (détection des vidéos, SPEC §7.17, 0.2.2, décision de
-- l'utilisateur du 2026-12-08). Il nomme le fichier à la place de celui de yt-dlp : un flux
-- repéré par l'extension n'a, pour yt-dlp, que le nom de sa liste (`manifest`,
-- `…-master`), quand l'onglet porte le vrai titre. NULL : le titre de yt-dlp, comme avant.
ALTER TABLE media_jobs ADD COLUMN title TEXT;
