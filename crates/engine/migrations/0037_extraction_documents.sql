-- Migration 0037 (2026-12-23, SPEC §7.28, phase 10, étape 3, lot 5) : extraction d'une
-- archive enregistrée dans un document (Android, destinations documents, SPEC §7.5 bis).
--
-- L'archive est lue par l'hôte, extraite dans le dossier d'attente de l'application
-- (`dest_dir`, dossier temporaire `staging`), puis copiée dans l'arborescence `dest_tree`
-- (l'arbre du document de l'archive), dans un dossier caché au nom de `staging`, qui prend
-- enfin son nom (`dest_name`, adresse `result_uri`). `archive` est alors l'adresse du
-- document, et `archive_name` son nom affiché (l'adresse ne finit pas toujours par lui).
-- L'étape de la copie est `committing`, notée avec `dest_tree` avant de toucher à
-- l'arborescence ; au démarrage, le dossier caché laissé par un arrêt est retrouvé par son
-- nom et effacé.
ALTER TABLE extractions ADD COLUMN dest_tree TEXT;
ALTER TABLE extractions ADD COLUMN archive_name TEXT;
ALTER TABLE extractions ADD COLUMN result_uri TEXT;
