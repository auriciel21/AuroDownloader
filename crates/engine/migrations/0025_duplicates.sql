-- Déjà téléchargé et doublons (F-46, SPEC §7.23, étape 8.4a, 2026-12-03).
--
-- La contrainte de tasks.pause_reason reçoit 'duplicate' avant ce script : la table tasks est
-- refaite par `store::rebuild_tasks_for_duplicates` (même procédure que la migration 18), qui
-- ne change que cette contrainte.

-- Tâche ajoutée avec la vérification (`checkDuplicate` de task.add) : sa préparation cherche
-- dans la bibliothèque un fichier terminé de même nom et de même taille. Remise à 0 quand la
-- tâche s'arrête pour cela : « Reprendre » continue sans revérifier.
ALTER TABLE tasks ADD COLUMN check_duplicate INTEGER NOT NULL DEFAULT 0
  CHECK (check_duplicate IN (0, 1));
-- Entrée de la bibliothèque trouvée par cette vérification.
ALTER TABLE tasks ADD COLUMN duplicate_of TEXT REFERENCES history(id) ON DELETE SET NULL;

-- Recherches de la vérification et des doublons (même SHA-256).
CREATE INDEX idx_history_url ON history (url) WHERE url IS NOT NULL;
CREATE INDEX idx_history_name_size ON history (display_name, total_bytes);
CREATE INDEX idx_history_sha256 ON history (sha256) WHERE sha256 IS NOT NULL;
