-- Migration 0034 (2026-12-16, SPEC §7.26, phase 9, étape 6) : verdict de l'analyse antivirus
-- du fichier d'une tâche, gardé aussi dans la bibliothèque.
--
-- scan_state : NULL (aucune analyse demandée), 'pending' (analyse à faire, tâche en
-- `post_processing` : reprise au démarrage), 'clean', 'suspect', 'error'.
-- scan_detail : nom de la menace (suspect) ou raison de l'erreur (`SCAN_UNAVAILABLE`,
-- `SCAN_FAILED`, `SCAN_TIMEOUT`), jamais un chemin ni la sortie entière de l'antivirus.
-- scan_at : heure du verdict (millisecondes Unix) ; scan_antivirus : `defender`, `clamav` ou
-- `custom`.
ALTER TABLE tasks ADD COLUMN scan_state TEXT
  CHECK (scan_state IN ('pending', 'clean', 'suspect', 'error'));
ALTER TABLE tasks ADD COLUMN scan_detail TEXT;
ALTER TABLE tasks ADD COLUMN scan_at INTEGER;
ALTER TABLE tasks ADD COLUMN scan_antivirus TEXT;
ALTER TABLE history ADD COLUMN scan_state TEXT
  CHECK (scan_state IN ('clean', 'suspect', 'error'));
ALTER TABLE history ADD COLUMN scan_detail TEXT;
ALTER TABLE history ADD COLUMN scan_at INTEGER;
ALTER TABLE history ADD COLUMN scan_antivirus TEXT;
