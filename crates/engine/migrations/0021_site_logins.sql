-- Identifiants des sites d'une copie (audit du Grabber G2, 2026-12-01, SPEC §7.18 ter) : une
-- copie ajoutée par une connexion à jeton lit le site sans eux, pages, ressources et fichiers
-- cochés compris, même quand le réglage remote.allowPrivate lui ouvre le réseau privé.
-- logins : 1, identifiants permis (canal local) ; 0, jamais. Les copies d'avant limitées au
-- réseau public (public_only) venaient toutes d'une connexion à jeton.
ALTER TABLE site_jobs ADD COLUMN logins INTEGER NOT NULL DEFAULT 1 CHECK (logins IN (0, 1));
UPDATE site_jobs SET logins = 0
 WHERE task_id IN (SELECT id FROM tasks WHERE public_only = 1);
