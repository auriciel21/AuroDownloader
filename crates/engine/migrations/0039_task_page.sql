-- Migration 0039 (2026-12-28, SPEC §7.13 bis, phase 11, étape 2) : page d'origine d'un
-- téléchargement.
--
-- `page_url` : adresse entière de la page où le lien a été trouvé, donnée par l'extension
-- (jamais d'une fenêtre privée) ; `null` : inconnue. Le `Referer` ne suffit pas : vers un
-- autre site, un navigateur n'envoie que l'accueil. Sans nom ni mot de passe.
ALTER TABLE tasks ADD COLUMN page_url TEXT;
