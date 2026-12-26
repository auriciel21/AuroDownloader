-- Migration 0038 (2026-12-26, F-20, SPEC §7.32, phase 10, étape 7, lot 4) : durée de partage
-- des torrents.
--
-- `seeded_ms` : temps de partage actif, cumulé d'une exécution à l'autre (état `seeding`,
-- torrent prêt dans la session ; ni pause, ni attente, ni revérification de départ). Compté
-- en mémoire et enregistré avec les octets envoyés, toutes les 5 secondes et à la fin de
-- chaque passage ; remis à zéro par un retéléchargement. La limite propre à une tâche est
-- la colonne `seed_time_limit_s`, présente depuis la migration 1 et inemployée jusque-là
-- (`null` : celle du réglage `torrent.seedLimitS`).
ALTER TABLE torrents ADD COLUMN seeded_ms INTEGER NOT NULL DEFAULT 0;
