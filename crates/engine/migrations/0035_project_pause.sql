-- Migration 0035 (2026-12-17, SPEC §7.27, phase 9, étape 7) : pause d'un projet.
--
-- paused : 1, le planificateur ne lance pas le projet (next_run_at reste NULL ; son
-- programme est gardé) ; « Lancer maintenant » reste possible ; la reprise recalcule son
-- prochain lancement. Un projet importé avec un programme arrive en pause.
ALTER TABLE projects ADD COLUMN paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1));
