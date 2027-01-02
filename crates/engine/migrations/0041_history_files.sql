-- Migration 0041 (2027-01-02, SPEC §7.37, phase 12, étape 5) : noms des fichiers d'un torrent
-- ou d'une copie de site, gardés avec l'entrée de la bibliothèque après le retrait de la tâche.
--
-- names : chemins relatifs, un par ligne (un nom nettoyé n'a pas de saut de ligne) ; fichiers
-- choisis d'un torrent ; pages et fichiers cochés d'une copie, sans le dossier de l'hôte. Une
-- tâche n'a de liste que sur une seule entrée, la dernière qui en avait une.
CREATE TABLE history_files (
  history_id TEXT PRIMARY KEY REFERENCES history(id) ON DELETE CASCADE,
  names      TEXT NOT NULL
);

-- Entrées dont la tâche est encore dans la liste ; pour les autres, les noms sont perdus.
INSERT INTO history_files (history_id, names)
SELECT h.id, n.names
  FROM (SELECT f.task_id AS task_id, group_concat(f.path, char(10)) AS names
          FROM task_files f JOIN tasks t ON t.id = f.task_id
         WHERE f.selected = 1 AND f.path <> t.display_name
         GROUP BY f.task_id
        UNION ALL
        SELECT task_id,
               group_concat(
                 CASE WHEN instr(path, '/') > 0
                       AND instr(lower(url), '://' || lower(replace(
                             substr(path, 1, instr(path, '/') - 1), '+', ':')) || '/') > 0
                      THEN substr(path, instr(path, '/') + 1) ELSE path END, char(10))
          FROM site_items
         WHERE kind IN ('page', 'file') AND path IS NOT NULL AND fetched_run IS NOT NULL
         GROUP BY task_id) n
  JOIN history h ON h.id = (SELECT id FROM history WHERE task_id = n.task_id
                             ORDER BY finished_at DESC, id DESC LIMIT 1);
