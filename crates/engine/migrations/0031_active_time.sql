-- Migration 0031 (2026-12-14, SPEC §7.23, « Statistiques », phase 9, étape 2) : temps passé à
-- l'état `active`, pour la vitesse moyenne des statistiques de la bibliothèque.
--
-- tasks.active_ms : somme des périodes `active` closes (millisecondes) ; 0 pour une tâche
-- nouvelle, NULL quand la durée est inconnue (tâche d'avant cette migration, ou arrêt brutal
-- pendant une période : sa fin est perdue, jamais inventée). Une période s'ajoute à NULL
-- sans le changer.
-- tasks.active_since : début de la période en cours (millisecondes Unix), NULL hors
-- `active`.
-- history.active_ms : durée de la tâche à l'écriture de l'entrée ; NULL si inconnue (et pour
-- les entrées d'avant).
ALTER TABLE tasks ADD COLUMN active_ms INTEGER DEFAULT 0;
UPDATE tasks SET active_ms = NULL;
ALTER TABLE tasks ADD COLUMN active_since INTEGER;
ALTER TABLE history ADD COLUMN active_ms INTEGER;
