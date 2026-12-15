-- Notifications du moteur (phase 9, étape 4, SPEC §7.24, 2026-12-15).

-- Destinations : un service (ntfy, Gotify, webhook), son adresse, la référence au coffre de
-- son jeton (le jeton lui-même n'est jamais en base, SPEC §5.1), les événements choisis
-- (liste JSON), le mode discret, la langue des messages, et le résultat du dernier envoi.
CREATE TABLE notify_targets (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    kind        TEXT NOT NULL CHECK (kind IN ('ntfy', 'gotify', 'webhook')),
    url         TEXT NOT NULL,
    secret_ref  TEXT,
    events      TEXT NOT NULL,
    discreet    INTEGER NOT NULL DEFAULT 0,
    enabled     INTEGER NOT NULL DEFAULT 1,
    language    TEXT NOT NULL DEFAULT 'fr' CHECK (language IN ('fr', 'en')),
    -- Réglée par une connexion à jeton (SPEC §7.19) : envoyée au réseau public seulement,
    -- sauf réglage `remote.allowPrivate`.
    public_only INTEGER NOT NULL DEFAULT 0,
    -- Dernier envoi réussi (millisecondes Unix) ; dernière erreur, effacée par un succès.
    last_ok_at  INTEGER,
    last_error  TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
