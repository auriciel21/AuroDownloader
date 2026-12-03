-- Migration 0022 (2026-12-03, SPEC §7.23, F-45, phase 8, étape 1) : l'historique devient la
-- bibliothèque des téléchargements. Adresse d'origine (source de rang le plus faible,
-- entière) et page source (page d'un plugin, sinon `Referer` transmis par le navigateur),
-- gardées dans la base seulement : jamais dans les journaux ni dans le diagnostic. Note et
-- tags donnés par l'utilisateur.
ALTER TABLE history ADD COLUMN url TEXT;
ALTER TABLE history ADD COLUMN page_url TEXT;
ALTER TABLE history ADD COLUMN note TEXT;

CREATE TABLE history_tags (
  history_id TEXT NOT NULL REFERENCES history(id) ON DELETE CASCADE,
  tag        TEXT NOT NULL,
  PRIMARY KEY (history_id, tag)
);
CREATE INDEX idx_history_tags_tag ON history_tags (tag);

-- Entrées d'avant : l'adresse et la page de leur tâche, si elle est encore dans la liste.
UPDATE history
   SET url = (SELECT url FROM sources s WHERE s.task_id = history.task_id
              ORDER BY s.rank, s.id LIMIT 1),
       page_url = COALESCE(
         (SELECT plugin_page FROM tasks t WHERE t.id = history.task_id),
         (SELECT value FROM task_headers h
           WHERE h.task_id = history.task_id AND lower(h.name) = 'referer'
             AND h.value IS NOT NULL))
 WHERE task_id IS NOT NULL;
