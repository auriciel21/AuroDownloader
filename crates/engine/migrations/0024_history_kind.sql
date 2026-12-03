-- Migration 0024 (2026-12-03, SPEC §7.23, F-45, phase 8, étape 3b) : sorte de la tâche d'une
-- entrée (http, torrent, media, site), pour la retélécharger comme elle l'a été : une vidéo
-- par sa page, pas comme un fichier. Les entrées d'avant la reprennent de leur tâche si elle
-- est encore là ; sinon NULL (traitée comme http).
ALTER TABLE history ADD COLUMN kind TEXT;
UPDATE history SET kind = (SELECT kind FROM tasks t WHERE t.id = history.task_id)
 WHERE task_id IS NOT NULL;
