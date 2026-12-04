-- Flux RSS, Atom et podcasts (F-47, SPEC §7.23, étape 8.5b, 2026-12-04).

-- Sorte de projet : copie d'un site (ou ses fichiers), ou flux. Un flux lit `page_url` à
-- chaque lancement et fait une tâche ordinaire de chaque fichier de ses éléments nouveaux ;
-- il n'a pas de tâche à lui (task_id reste NULL).
ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'site' CHECK (kind IN ('site', 'feed'));
-- Flux : éléments pris au premier passage, les plus récents (0 à 100) ; les autres sont
-- notés vus sans être pris.
ALTER TABLE projects ADD COLUMN feed_first INTEGER CHECK (feed_first IS NULL OR feed_first BETWEEN 0 AND 100);
-- Flux : validateurs de la dernière lecture (`If-None-Match`, `If-Modified-Since`).
ALTER TABLE projects ADD COLUMN feed_etag TEXT;
ALTER TABLE projects ADD COLUMN feed_modified TEXT;
-- Flux : dernier passage fini, éléments nouveaux pris et erreur ; NULL avant le premier.
ALTER TABLE projects ADD COLUMN feed_found INTEGER CHECK (feed_found IS NULL OR feed_found >= 0);
ALTER TABLE projects ADD COLUMN feed_error TEXT;
ALTER TABLE projects ADD COLUMN feed_checked_at INTEGER;

-- Éléments d'un flux déjà vus : jamais repris. `taken` : ses fichiers sont devenus des
-- tâches (faux : écarté au premier passage, ou aucun fichier gardé par les filtres).
CREATE TABLE feed_items (
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  item_key   TEXT NOT NULL,
  seen_at    INTEGER NOT NULL,
  taken      INTEGER NOT NULL CHECK (taken IN (0, 1)),
  PRIMARY KEY (project_id, item_key)
) WITHOUT ROWID;
