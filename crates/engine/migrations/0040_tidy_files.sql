-- Migration 0040 (2026-12-28, SPEC §7.33, phase 11, étape 4) : rangement selon l'âge.
--
-- Un fichier par ligne, noté dans la transaction qui termine son téléchargement quand sa
-- règle a l'action « après N jours » ; la ligne sert aussi de journal à l'action, écrit
-- avant de toucher au disque, puis de bilan (30 jours). Sans clé étrangère : la tâche, la
-- règle ou l'entrée de la bibliothèque peuvent disparaître avant.
--
-- group_id : la ligne du fichier principal (lui-même, ou la vidéo d'un sous-titre, qui la
--            suit) ;
-- base : dossier des téléchargements de l'ajout, base d'un dossier relatif ;
-- size, modified_ns : le fichier à sa fin ; changé depuis, il n'est plus touché ;
-- state : waiting (attend son jour), moving (nom final `to_path` réservé dans `name_claims`
--         au nom de la ligne, `temp_path` pour une copie vers un autre volume), moved
--         (copie enregistrée, original à effacer), trashing, done, kept (laissé en place
--         pour de bon, `reason` dit pourquoi) ;
-- tried_at : dernier passage qui l'a examiné ; acted_at : fin de l'action.
CREATE TABLE tidy_files (
  id          TEXT PRIMARY KEY,
  group_id    TEXT NOT NULL,
  task_id     TEXT,
  history_id  TEXT,
  rule_id     TEXT NOT NULL,
  rule_name   TEXT NOT NULL DEFAULT '',
  action      TEXT NOT NULL CHECK (action IN ('move', 'trash')),
  path        TEXT NOT NULL,
  base        TEXT NOT NULL,
  size        INTEGER NOT NULL,
  modified_ns INTEGER,
  finished_at INTEGER NOT NULL,
  state       TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN
                ('waiting', 'moving', 'moved', 'trashing', 'done', 'kept')),
  reason      TEXT,
  error       TEXT,
  to_path     TEXT,
  temp_path   TEXT,
  tried_at    INTEGER,
  acted_at    INTEGER
);
CREATE INDEX tidy_files_by_state ON tidy_files (state, rule_id, finished_at);
CREATE INDEX tidy_files_by_task ON tidy_files (task_id);
CREATE INDEX tidy_files_by_group ON tidy_files (group_id);

-- Fichier mis à la corbeille par une règle : quand, et le nom de la règle. Survit au bilan ;
-- effacé si l'utilisateur retrouve le fichier (« Le retrouver… »).
ALTER TABLE history ADD COLUMN trashed_at INTEGER;
ALTER TABLE history ADD COLUMN trashed_rule TEXT;
