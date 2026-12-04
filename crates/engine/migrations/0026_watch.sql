-- Surveillance (F-47, SPEC §7.23, étape 8.5a, 2026-12-04).

-- Programme d'un projet à intervalle : toutes les `schedule_every` minutes (15 minutes à
-- 7 jours), compté depuis le dernier lancement ; à la place de l'heure fixe (schedule_time
-- est alors NULL). NULL : pas d'intervalle.
ALTER TABLE projects ADD COLUMN schedule_every INTEGER
  CHECK (schedule_every IS NULL OR schedule_every BETWEEN 15 AND 10080);
-- Nouveaux fichiers seulement (« Surveiller cette page ») : un fichier copié par un
-- lancement précédent n'est jamais redemandé ni retéléchargé, même changé sur le site.
ALTER TABLE projects ADD COLUMN new_only INTEGER NOT NULL DEFAULT 0 CHECK (new_only IN (0, 1));
-- La même règle, recopiée dans la copie que le projet lance.
ALTER TABLE site_jobs ADD COLUMN new_only INTEGER NOT NULL DEFAULT 0 CHECK (new_only IN (0, 1));
