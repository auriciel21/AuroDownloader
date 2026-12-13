-- Destination document (SPEC 7.5 bis, Android, conception du 2026-12-13) : le fichier se
-- télécharge dans le dossier d'attente de l'application, puis le moteur le copie dans un
-- dossier du sélecteur de stockage (carte SD, Nextcloud, Drive…), par l'hôte.
--
-- tree_uri : adresse content:// de l'arbre choisi ; label : son nom lisible (200 caractères
-- au plus). state : waiting (téléchargement en cours, ou copie à refaire), copying (copie en
-- cours : document_uri, s'il est là, désigne un document partiel à effacer avant de
-- recommencer), done (copie faite, enregistrée avec la fin de la tâche). document_uri et
-- display_name : le document créé par l'hôte et son nom réel, écrits avant la première
-- écriture dans le document (le journal de la copie). done_bytes : octets copiés.
CREATE TABLE task_exports (
  task_id      TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  tree_uri     TEXT NOT NULL,
  label        TEXT NOT NULL,
  state        TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting','copying','done')),
  document_uri TEXT,
  display_name TEXT,
  done_bytes   INTEGER NOT NULL DEFAULT 0 CHECK (done_bytes >= 0),
  CHECK (state = 'copying' OR state = 'done' OR document_uri IS NULL),
  CHECK (state <> 'done' OR document_uri IS NOT NULL)
);
