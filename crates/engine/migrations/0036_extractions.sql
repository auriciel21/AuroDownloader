-- Migration 0036 (2026-12-21, SPEC §7.28, phase 10, étape 3) : extractions des archives.
--
-- Journal de chaque extraction, écrit avant de toucher au disque. Une extraction s'écrit
-- dans le dossier temporaire caché `staging` de `dest_dir` (le dossier de l'archive) ; son
-- nom final `dest_name` est choisi et réservé (`name_claims`, au nom de l'extraction)
-- avant le renommage (`committing`), puis la réservation part dans la transaction qui la
-- termine (`done`). Au démarrage, une extraction non finie est reprise : renommage fait,
-- elle est finie ; sinon son dossier temporaire est effacé et elle est `interrupted`.
--
-- task_id, history_id : sans clé étrangère, le résultat survit au retrait de la tâche ;
-- seule la dernière extraction finie d'une même archive est gardée.
CREATE TABLE extractions (
  id            TEXT PRIMARY KEY,
  task_id       TEXT,
  history_id    TEXT,
  file_index    INTEGER,
  archive       TEXT NOT NULL,
  dest_dir      TEXT NOT NULL,
  staging       TEXT NOT NULL,
  state         TEXT NOT NULL CHECK (state IN
                  ('queued', 'running', 'committing', 'done', 'failed', 'canceled',
                   'interrupted', 'refused')),
  origin        TEXT NOT NULL DEFAULT 'manual' CHECK (origin IN ('manual', 'rule')),
  confirm       INTEGER NOT NULL DEFAULT 0 CHECK (confirm IN (0, 1)),
  dest_name     TEXT,
  is_file       INTEGER NOT NULL DEFAULT 0 CHECK (is_file IN (0, 1)),
  total_bytes   INTEGER,
  done_bytes    INTEGER NOT NULL DEFAULT 0,
  report        TEXT,
  error_code    TEXT,
  error_cause   TEXT,
  error_message TEXT,
  created_at    INTEGER NOT NULL,
  finished_at   INTEGER
);
CREATE INDEX extractions_by_task ON extractions (task_id, created_at);
CREATE INDEX extractions_by_history ON extractions (history_id, created_at);
CREATE INDEX extractions_by_state ON extractions (state);
