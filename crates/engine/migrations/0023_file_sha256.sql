-- Migration 0023 (2026-12-03, SPEC §7.23, F-45, phase 8, étape 2) : SHA-256 du fichier fini
-- d'une tâche, calculée à la fin (`verifying`) avant son nom final, puis recopiée dans la
-- bibliothèque à la fin de la tâche. Effacée par un retéléchargement.
ALTER TABLE tasks ADD COLUMN sha256 TEXT;
