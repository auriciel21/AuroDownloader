//! `auro` : ligne de commande d'AuroDownloader (F-40).
//!
//! La CLI est un client du moteur `aurod`, qu'elle joint par le protocole JSON-RPC sur le
//! point d'accès local (SPEC §6) et qu'elle démarre s'il ne tourne pas. Commandes : `add`,
//! `get` (ajoute et suit jusqu'à la fin), `list`, `pause`, `resume`, `cancel`, `remove`,
//! `watch`, `files` (fichiers d'un torrent), `limit` (limites de débit), `config`
//! (réglages), `video` (yt-dlp et ffmpeg), `queue`, `engine`. Sans moteur : `probe` prépare
//! une tâche sans rien télécharger (SPEC §7.1), `db migrate` crée ou met à jour une base,
//! et `direct` exécute une tâche avec la bibliothèque du moteur (bancs, dépannage).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use auro_engine::io::checksum::Checksum;
use auro_engine::net::Client;
use auro_engine::paths;
use clap::{Parser, Subcommand};
use serde_json::json;

mod direct;
mod display;
mod links;
mod remote;
mod video;

use auro_cli::client;

use client::{Rpc, Target};
use display::Limit;
use remote::AddOptions;

/// Binaires statiques de l'archive pour serveur (musl, étape 8.6b) : mimalloc à la place de
/// l'allocateur de musl, trop coûteux en processeur avec beaucoup de connexions
/// (`docs/MESURES.md`, 2026-12-05) ; `auro direct` et `get` téléchargent aussi.
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser)]
#[command(
    name = "auro",
    version,
    about = "AuroDownloader : ligne de commande",
    disable_help_flag = true,
    disable_version_flag = true
)]
struct Cli {
    /// Affiche l'aide (-h : résumé)
    #[arg(short = 'h', long = "help", action = clap::ArgAction::Help, global = true)]
    help: Option<bool>,

    /// Affiche la version
    #[arg(short = 'V', long = "version", action = clap::ArgAction::Version)]
    version: Option<bool>,

    /// Point d'accès du moteur : canal nommé (Windows) ou socket (Unix)
    #[arg(long, global = true, value_name = "NOM")]
    endpoint: Option<String>,

    /// Ne pas démarrer le moteur s'il ne tourne pas
    #[arg(long, global = true)]
    no_start: bool,

    /// Autorités de certification à ajouter à celles du système (fichier PEM) : pour
    /// `probe`, `direct` et le moteur démarré par cette commande. La validation des
    /// certificats reste stricte.
    #[arg(long, global = true, value_name = "FICHIER")]
    ca_cert: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

/// Connexions : de 1 à 32.
fn connections() -> clap::builder::RangedI64ValueParser<u32> {
    clap::value_parser!(u32).range(1..=32)
}

#[derive(Subcommand)]
enum Command {
    /// Ajoute des téléchargements au moteur, sans attendre
    Add {
        /// Adresses HTTP(S) ou FTP(S), liens magnet, fichiers .torrent, ou fichiers Metalink
        /// (.meta4, .metalink : une tâche par fichier décrit)
        #[arg(required = true)]
        urls: Vec<String>,
        /// Dossier de destination
        #[arg(short = 'o', long, default_value = ".")]
        dir: PathBuf,
        /// Dossier des téléchargements du moteur au lieu de -o : les règles de rangement
        /// y choisissent le dossier et le nom (auro rules)
        #[arg(long, conflicts_with = "dir")]
        auto: bool,
        /// Nombre de connexions (1 à 32 ; automatique sinon)
        #[arg(short = 'c', long, value_parser = connections())]
        connections: Option<u32>,
        /// File (nom ou identifiant)
        #[arg(short = 'q', long)]
        queue: Option<String>,
        /// Limite de débit de chaque tâche (500K, 2M…)
        #[arg(short = 'l', long, value_name = "DÉBIT", value_parser = display::parse_limit)]
        limit: Option<Limit>,
        /// Ajouter en pause
        #[arg(long)]
        paused: bool,
        /// En-tête HTTP « Nom: valeur », à répéter (Referer, Cookie…). Cookie et
        /// Authorization vont au coffre du système, mais restent visibles dans
        /// l'historique du terminal
        #[arg(short = 'H', long = "header", value_name = "EN-TÊTE", value_parser = display::parse_header)]
        headers: Vec<(String, String)>,
        /// Empreinte attendue du fichier (une seule adresse), vérifiée avant qu'il prenne
        /// son nom : « sha256:… », « sha1:… », « md5:… », ou la valeur seule
        #[arg(long, value_name = "EMPREINTE", value_parser = display::parse_checksum)]
        checksum: Option<Checksum>,
        /// Miroir du même fichier (une seule adresse), à répéter : le moteur vérifie qu'il
        /// sert bien les mêmes octets, puis répartit le téléchargement
        #[arg(short = 'm', long = "mirror", value_name = "ADRESSE")]
        mirrors: Vec<String>,
        /// Fichiers d'un Metalink à ajouter : « 0,2-4 » (rangs montrés par auro metalink) ;
        /// tous sinon
        #[arg(long, value_name = "RANGS", value_parser = parse_selection)]
        select: Option<Selection>,
        /// L'adresse telle quelle, même si un plugin prend son site en charge
        #[arg(long)]
        no_plugin: bool,
        /// Même si l'adresse, ou un fichier de même nom et de même taille, est déjà dans la
        /// bibliothèque (sinon : refusée, ou arrêtée avant de télécharger)
        #[arg(long)]
        force: bool,
    },
    /// Télécharge un fichier et suit l'avancement (Ctrl-C met la tâche en pause)
    Get {
        /// Adresse HTTP(S) ou FTP(S), lien magnet, fichier .torrent, ou fichier Metalink
        url: String,
        /// Dossier de destination
        #[arg(short = 'o', long, default_value = ".")]
        dir: PathBuf,
        /// Dossier des téléchargements du moteur au lieu de -o : les règles de rangement
        /// y choisissent le dossier et le nom (auro rules)
        #[arg(long, conflicts_with = "dir")]
        auto: bool,
        /// Nombre de connexions (1 à 32 ; automatique sinon)
        #[arg(short = 'c', long, value_parser = connections())]
        connections: Option<u32>,
        /// File (nom ou identifiant)
        #[arg(short = 'q', long)]
        queue: Option<String>,
        /// Limite de débit de la tâche (500K, 2M…)
        #[arg(short = 'l', long, value_name = "DÉBIT", value_parser = display::parse_limit)]
        limit: Option<Limit>,
        /// En-tête HTTP « Nom: valeur », à répéter (voir `add`)
        #[arg(short = 'H', long = "header", value_name = "EN-TÊTE", value_parser = display::parse_header)]
        headers: Vec<(String, String)>,
        /// Empreinte attendue du fichier (voir `add`)
        #[arg(long, value_name = "EMPREINTE", value_parser = display::parse_checksum)]
        checksum: Option<Checksum>,
        /// Miroir du même fichier, à répéter (voir `add`)
        #[arg(short = 'm', long = "mirror", value_name = "ADRESSE")]
        mirrors: Vec<String>,
        /// Fichiers d'un Metalink à ajouter : « 0,2-4 » (rangs montrés par auro metalink) ;
        /// tous sinon
        #[arg(long, value_name = "RANGS", value_parser = parse_selection)]
        select: Option<Selection>,
        /// Même si l'adresse, ou un fichier de même nom et de même taille, est déjà dans la
        /// bibliothèque (sinon : refusée, ou arrêtée avant de télécharger)
        #[arg(long)]
        force: bool,
    },
    /// Liste les tâches
    List {
        /// États à montrer (queued, active, paused, retry_wait, completed, failed…)
        #[arg(short = 's', long = "state")]
        states: Vec<String>,
        /// File (nom ou identifiant)
        #[arg(short = 'q', long)]
        queue: Option<String>,
    },
    /// Met des tâches en pause
    Pause {
        #[arg(required = true)]
        task_ids: Vec<String>,
    },
    /// Remet en file des tâches en pause ou en échec
    Resume {
        #[arg(required = true)]
        task_ids: Vec<String>,
    },
    /// Annule des tâches
    Cancel {
        #[arg(required = true)]
        task_ids: Vec<String>,
        /// Supprimer aussi les fichiers partiels
        #[arg(long)]
        delete_files: bool,
    },
    /// Retire de la liste des tâches finies (terminées, en échec ou annulées)
    Remove {
        #[arg(required = true)]
        task_ids: Vec<String>,
        /// Supprimer aussi le fichier : le fichier final d'une tâche terminée, le fichier
        /// partiel des autres
        #[arg(long)]
        delete_files: bool,
    },
    /// Retélécharge depuis le début des tâches terminées, en échec, annulées ou en pause
    Restart {
        #[arg(required = true)]
        task_ids: Vec<String>,
        /// Remplacer le fichier déjà téléchargé ; sinon il reste, et le nouveau prend un
        /// autre nom
        #[arg(long)]
        delete_files: bool,
    },
    /// Déplace ou renomme le fichier d'une tâche qui ne tourne pas (le fichier final d'une
    /// tâche terminée, le fichier partiel des autres)
    Move {
        task_id: String,
        /// Nouveau dossier (existant)
        #[arg(short = 'o', long)]
        dir: Option<PathBuf>,
        /// Nouveau nom du fichier
        #[arg(short = 'n', long)]
        name: Option<String>,
    },
    /// Remplace l'adresse d'une tâche qui ne tourne pas, par exemple un lien expiré ; pour
    /// une tâche commencée, la nouvelle adresse doit donner le même fichier. Sans adresse,
    /// montre la page d'origine et attend 10 minutes au plus le lien neuf que l'extension
    /// captera dans le navigateur
    Refresh {
        task_id: String,
        url: Option<String>,
    },
    /// Ajoute un miroir à une tâche pas encore terminée (le même fichier ailleurs) ; sans
    /// adresse, montre ses sources : rang, état, débit, raison d'un refus
    Mirror {
        task_id: String,
        url: Option<String>,
    },
    /// Donne, change ou retire l'empreinte attendue du fichier d'une tâche pas encore
    /// terminée ; après un échec CHECKSUM_MISMATCH, `auro resume` vérifie de nouveau le
    /// fichier reçu, sans le retélécharger
    Checksum {
        task_id: String,
        /// « sha256:… », « sha1:… », « md5:… », ou la valeur seule
        #[arg(value_name = "EMPREINTE", value_parser = display::parse_checksum,
              required_unless_present = "clear")]
        checksum: Option<Checksum>,
        /// Retirer l'empreinte
        #[arg(long, conflicts_with = "checksum")]
        clear: bool,
    },
    /// Suit l'avancement des tâches (toutes celles en cours par défaut)
    Watch { task_ids: Vec<String> },
    /// Liens d'une page, d'un fichier texte ou CSV, ou de l'entrée standard (« - ») : nom,
    /// taille et adresse des fichiers trouvés ; avec --add, les ajoute
    Links {
        /// Adresse d'une page, fichier texte ou CSV, ou « - »
        source: String,
        /// Extensions à garder : « iso,zip »
        #[arg(
            short = 'e',
            long = "ext",
            value_name = "EXTENSIONS",
            value_delimiter = ','
        )]
        extensions: Vec<String>,
        /// Expression régulière que l'adresse doit contenir
        #[arg(long, value_name = "EXPRESSION")]
        regex: Option<String>,
        /// Taille minimale (500K, 2M, 1G) ; une taille inconnue écarte le lien
        #[arg(long, value_name = "TAILLE", value_parser = parse_size)]
        min_size: Option<u64>,
        /// Taille maximale ; une taille inconnue écarte le lien
        #[arg(long, value_name = "TAILLE", value_parser = parse_size)]
        max_size: Option<u64>,
        /// Montrer aussi les pages et les liens sans extension
        #[arg(long)]
        all: bool,
        /// Ne pas demander la taille des fichiers (aucune requête vers eux)
        #[arg(long, conflicts_with_all = ["min_size", "max_size"])]
        no_sizes: bool,
        /// Ajouter les liens gardés
        #[arg(long)]
        add: bool,
        /// Dossier de destination (avec --add)
        #[arg(short = 'o', long, default_value = ".", requires = "add")]
        dir: PathBuf,
        /// Ajouter en pause (avec --add)
        #[arg(long, requires = "add")]
        paused: bool,
        /// Ajouter même les liens déjà dans la bibliothèque (avec --add ; sinon : sautés)
        #[arg(long, requires = "add")]
        force: bool,
        /// Explorer le site de lien en lien, jusqu'à ce niveau (1 à 5) : pages du même hôte,
        /// robots.txt respecté, 2 pages à la fois
        #[arg(long, value_name = "NIVEAU", value_parser = clap::value_parser!(u8).range(1..=5))]
        depth: Option<u8>,
        /// Pages lues au plus (avec --depth ; 200 par défaut, 2000 au plus)
        #[arg(long, value_name = "N", requires = "depth",
              value_parser = clap::value_parser!(u32).range(1..=2000))]
        max_pages: Option<u32>,
        /// Pages à ne pas ouvrir (avec --depth), expression régulière sur l'adresse ; par
        /// défaut les pages de déconnexion et les liens de tri des listes de dossiers
        /// (?C=M;O=A…) ; « '' » : aucune
        #[arg(long, value_name = "EXPRESSION", requires = "depth")]
        exclude: Option<String>,
        /// Seulement les pages sous le dossier de la page de départ (avec --depth)
        #[arg(long, requires = "depth")]
        same_folder: bool,
        /// Lire aussi les pages que robots.txt refuse aux robots (avec --depth)
        #[arg(long, requires = "depth")]
        ignore_robots: bool,
        /// Garder l'arborescence du site : hôte/dossiers sous le dossier de destination
        /// (avec --depth et --add)
        #[arg(long, requires_all = ["depth", "add"])]
        tree: bool,
    },
    /// Copie un site pour la navigation hors ligne : pages lues de lien en lien (même hôte,
    /// robots.txt respecté), avec leurs images, styles, scripts et polices, liens réécrits
    /// vers la copie. Avec -e, --regex, --min-size ou --max-size, explore d'abord le site et
    /// copie aussi les fichiers gardés (comme auro links). Suit la copie jusqu'à la fin ;
    /// Ctrl-C la met en pause
    Site {
        /// Adresse de la page de départ
        page: String,
        /// Dossier de destination ; la copie y prend un dossier au nom de l'hôte
        #[arg(short = 'o', long, default_value = ".")]
        dir: PathBuf,
        /// Niveau le plus profond (1 à 5) : 1, la page et les pages qu'elle cite
        #[arg(long, value_name = "NIVEAU", default_value_t = 1,
              value_parser = clap::value_parser!(u8).range(1..=5))]
        depth: u8,
        /// Pages copiées au plus (200 par défaut, 2000 au plus)
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=2000))]
        max_pages: Option<u32>,
        /// Pages à ne pas ouvrir, expression régulière sur l'adresse ; par défaut les pages
        /// de déconnexion et les liens de tri des listes de dossiers (?C=M;O=A…) ; « '' » :
        /// aucune
        #[arg(long, value_name = "EXPRESSION")]
        exclude: Option<String>,
        /// Seulement les pages sous le dossier de la page de départ
        #[arg(long)]
        same_folder: bool,
        /// Lire aussi les pages que robots.txt refuse aux robots
        #[arg(long)]
        ignore_robots: bool,
        /// Volume des pages et ressources (1M à 20G, 1G par défaut) ; atteint, la copie
        /// s'arrête d'explorer
        #[arg(long, value_name = "TAILLE", value_parser = parse_volume)]
        max_volume: Option<u64>,
        /// Fichiers à copier aussi, par leurs extensions : « pdf,zip »
        #[arg(
            short = 'e',
            long = "ext",
            value_name = "EXTENSIONS",
            value_delimiter = ','
        )]
        extensions: Vec<String>,
        /// Fichiers à copier aussi : expression régulière que leur adresse doit contenir
        #[arg(long, value_name = "EXPRESSION")]
        regex: Option<String>,
        /// Taille minimale d'un fichier copié (500K, 2M, 1G) ; une taille inconnue l'écarte
        #[arg(long, value_name = "TAILLE", value_parser = parse_size)]
        min_size: Option<u64>,
        /// Taille maximale d'un fichier copié ; une taille inconnue l'écarte
        #[arg(long, value_name = "TAILLE", value_parser = parse_size)]
        max_size: Option<u64>,
        /// Ne pas demander la taille des fichiers trouvés
        #[arg(long, conflicts_with_all = ["min_size", "max_size"])]
        no_sizes: bool,
        /// Connexions par fichier copié (1 à 32 ; automatique sinon)
        #[arg(short = 'c', long, value_parser = connections())]
        connections: Option<u32>,
        /// File (nom ou identifiant)
        #[arg(short = 'q', long)]
        queue: Option<String>,
        /// Limite de débit de la copie (500K, 2M…)
        #[arg(short = 'l', long, value_name = "DÉBIT", value_parser = display::parse_limit)]
        limit: Option<Limit>,
        /// Ajouter en pause, sans suivre
        #[arg(long)]
        paused: bool,
    },
    /// Projets : explorations enregistrées sous un nom, relancées à la main ou à heure fixe ;
    /// la copie se met à jour sur place (ce qui n'a pas changé sur le serveur est gardé)
    Project {
        #[command(subcommand)]
        action: ProjectAction,
    },
    /// Export et import des réglages par un fichier JSON, sans aucun mot de passe, jeton ni
    /// clé : pour les garder, ou les recopier sur une autre machine
    Settings {
        #[command(subcommand)]
        action: SettingsAction,
    },
    /// Contenu d'un fichier Metalink (.meta4, .metalink ; fichier ou adresse) : fichiers,
    /// rangs, empreintes et sources, sans rien ajouter
    Metalink {
        /// Fichier local ou adresse
        source: String,
    },
    /// Fichiers d'un torrent ; avec --select, ceux à télécharger (les autres sont laissés)
    Files {
        task_id: String,
        /// Rangs des fichiers à garder : « 0,2-4 » (rangs montrés par auro files)
        #[arg(long, value_name = "RANGS", value_parser = parse_selection)]
        select: Option<Selection>,
    },
    /// Limite de débit, globale par défaut, ou d'une tâche ou d'une file ; sans débit,
    /// l'affiche. Elle s'applique aussitôt aux téléchargements en cours.
    Limit {
        /// Débit par seconde (800000, 500K, 2M, 1.5G) ou « none » pour la retirer
        #[arg(value_name = "DÉBIT", value_parser = display::parse_limit)]
        rate: Option<Limit>,
        /// Tâche dont changer la limite
        #[arg(short = 't', long, conflicts_with_all = ["queue", "upload"])]
        task: Option<String>,
        /// File (nom ou identifiant) dont changer la limite
        #[arg(short = 'q', long, conflicts_with = "upload")]
        queue: Option<String>,
        /// Limite d'envoi des torrents aux autres pairs, globale
        #[arg(long)]
        upload: bool,
    },
    /// Réglages du moteur : sans argument, tous ; avec une clé, le sien ; avec une valeur,
    /// le change (true/false, un nombre, un texte, ou « none » pour retirer la valeur).
    /// Par exemple : torrent.ratioLimit 1.5, torrent.seedLimitS 6h (durée de partage : 90m,
    /// 6h, 3j ou none), torrent.interface none, media.autoUpdate false
    Config {
        key: Option<String>,
        value: Option<String>,
    },
    /// Vidéos de pages web, par yt-dlp et ffmpeg (sites sans DRM)
    Video {
        #[command(subcommand)]
        action: VideoAction,
    },
    /// Historique des téléchargements, les plus récents d'abord (terminés, et ceux en
    /// échec ou annulés une fois retirés de la liste), avec leur adresse, leurs tags et leur
    /// note
    #[command(args_conflicts_with_subcommands = true)]
    History {
        #[command(subcommand)]
        action: Option<HistoryAction>,
        /// Recherche dans le nom, le chemin, le site, l'adresse, la note ou les tags : mots tous
        /// exigés, sans casse ni accents ; "phrase", -exclu, site:, tag:, type:, ext:, tailles
        /// (>4G, <100M), depuis:2026-01, avant:…, depuis:30j, état:échec, doublon. Entre
        /// guillemets pour une exclusion, une phrase ou une taille (le shell lirait > et <) :
        /// 'rapport -brouillon "mot à mot" >4G'
        #[arg(value_name = "RECHERCHE")]
        query: Vec<String>,
        /// Seulement les entrées qui ont ce tag
        #[arg(long, conflicts_with = "clear")]
        tag: Option<String>,
        /// Seulement ces types (compressed, documents, images, music, programs, video,
        /// other), séparés par des virgules
        #[arg(
            long = "type",
            value_name = "TYPES",
            value_delimiter = ',',
            conflicts_with = "clear"
        )]
        types: Vec<String>,
        /// Seulement ce site (ou ses sous-domaines)
        #[arg(long, conflicts_with = "clear")]
        site: Option<String>,
        /// Taille au moins (10M, 1.5G…)
        #[arg(long, value_name = "TAILLE", value_parser = parse_size, conflicts_with = "clear")]
        min_size: Option<u64>,
        /// Taille au plus
        #[arg(long, value_name = "TAILLE", value_parser = parse_size, conflicts_with = "clear")]
        max_size: Option<u64>,
        /// Seulement les entrées finies depuis cette date (AAAA-MM-JJ, heure locale)
        #[arg(long, value_name = "DATE", conflicts_with = "clear")]
        since: Option<String>,
        /// Seulement ces états de fin (completed, failed, cancelled), séparés par des virgules
        #[arg(
            long = "state",
            value_name = "ÉTATS",
            value_delimiter = ',',
            conflicts_with = "clear"
        )]
        states: Vec<String>,
        /// Seulement les doublons : fichiers de même empreinte SHA-256 téléchargés plusieurs
        /// fois
        #[arg(long, conflicts_with = "clear")]
        duplicates: bool,
        /// Au format CSV (virgules, RFC 4180), pour un tableur ou un script
        #[arg(long, conflicts_with = "clear")]
        csv: bool,
        /// Effacer tout l'historique (ni les tâches ni les fichiers)
        #[arg(long, conflicts_with = "query")]
        clear: bool,
    },
    /// Statistiques de la bibliothèque : fichiers terminés et volume par mois, par type et
    /// par site, vitesse moyenne ; sur les entrées que garde la recherche (même syntaxe
    /// qu'auro history), toute la bibliothèque sans recherche
    Stats {
        /// Recherche, comme celle d'auro history (entre guillemets pour une exclusion, une
        /// phrase ou une taille)
        #[arg(value_name = "RECHERCHE")]
        query: Vec<String>,
        /// La réponse du moteur en JSON, telle quelle
        #[arg(long)]
        json: bool,
    },
    /// Contenu d'une archive sans l'extraire (ZIP, 7z, RAR, TAR, compressée ou non) : à son
    /// adresse avant le téléchargement (ZIP et 7z), d'un fichier de cette machine (lu sans
    /// le moteur), ou du fichier d'une tâche terminée ; programmes, chemins dangereux,
    /// fichiers chiffrés et bombes de décompression signalés
    Archive {
        /// Adresse, fichier, ou identifiant d'une tâche terminée
        #[arg(value_name = "CIBLE")]
        target: String,
        /// Rang du fichier d'un torrent à plusieurs fichiers (voir auro files)
        #[arg(long, value_name = "RANG")]
        file: Option<u32>,
        /// Toutes les entrées, sans la coupe de l'affichage à 200 lignes
        #[arg(long)]
        all: bool,
        /// La réponse en JSON, telle quelle
        #[arg(long)]
        json: bool,
    },
    /// Extrait une archive (ZIP, 7z, TAR, compressée ou non) dans un dossier neuf à côté
    /// d'elle (un fichier compressé seul : un fichier à côté), sans jamais remplacer un
    /// fichier ; chemins dangereux et liens jamais écrits, tout ou rien en cas d'erreur. Un
    /// fichier de cette machine s'extrait sans le moteur ; le fichier d'une tâche terminée
    /// ou d'une entrée de la bibliothèque, par le moteur (Ctrl-C : annulée). Archive
    /// chiffrée (ZIP, 7z) : mot de passe demandé sans écho, trois essais ; sans terminal,
    /// fichiers chiffrés sautés
    Extract {
        /// Fichier d'archive de cette machine, ou identifiant d'une tâche terminée (d'une
        /// entrée de la bibliothèque avec --history)
        #[arg(value_name = "CIBLE", required_unless_present_any = ["list", "cancel"])]
        target: Option<String>,
        /// Rang du fichier d'un torrent à plusieurs fichiers (voir auro files)
        #[arg(long, value_name = "RANG")]
        file: Option<u32>,
        /// La cible est l'identifiant d'une entrée de la bibliothèque (auro history)
        #[arg(long)]
        history: bool,
        /// Extrait quand même une archive signalée comme bombe de décompression
        #[arg(long)]
        yes: bool,
        /// Lit le mot de passe de l'archive sur l'entrée standard (une ligne ; scripts)
        #[arg(long, conflicts_with = "no_password")]
        password_stdin: bool,
        /// Ne demande pas de mot de passe : fichiers chiffrés sautés
        #[arg(long)]
        no_password: bool,
        /// Met l'archive à la corbeille après une extraction complète (jamais un fichier d'un
        /// torrent ; pas sous Android)
        #[arg(long)]
        trash: bool,
        /// Extractions du moteur en attente et en cours
        #[arg(long, conflicts_with_all = ["target", "cancel", "file", "history", "yes", "password_stdin", "no_password", "trash"])]
        list: bool,
        /// Annule une extraction du moteur (identifiant donné par --list)
        #[arg(long, value_name = "EXTRACTION", conflicts_with_all = ["target", "file", "history", "yes", "password_stdin", "no_password", "trash"])]
        cancel: Option<String>,
    },
    /// Analyse antivirus des fichiers téléchargés (Microsoft Defender, ClamAV ou un autre
    /// programme) : réglage, analyse de chaque fichier fini, analyse à la demande ; sans
    /// argument, montre les réglages
    Scan {
        #[command(subcommand)]
        action: Option<ScanAction>,
    },
    /// Proxy des connexions HTTP(S) : celui du système (par défaut), aucun, ou un proxy
    /// choisi ; sans argument, l'affiche
    Proxy {
        #[command(subcommand)]
        action: Option<ProxyAction>,
    },
    /// Règles de rangement : dossier, nom, extraction et commande de fin des tâches ajoutées sans
    /// dossier (--auto, extension, page) ; la première règle activée qui correspond
    /// l'emporte. Sans argument, les montre
    Rules {
        #[command(subcommand)]
        action: Option<RulesAction>,
    },
    /// Rangement selon l'âge : fichiers que les règles déplaceront ou mettront à la corbeille
    /// (rules add --after-days), et derniers rangements. Sans argument, les montre
    Tidy {
        #[command(subcommand)]
        action: Option<TidyAction>,
    },
    /// Diagnostic du moteur, sans adresses ni identifiants : état résumé et journaux
    /// nettoyés, montrés ; avec --save, enregistrés dans une archive .zip à joindre à un
    /// signalement
    Diagnostic {
        /// Archive à écrire (.zip), jamais par-dessus un fichier existant
        #[arg(long, value_name = "FICHIER")]
        save: Option<PathBuf>,
    },
    /// Dossier des téléchargements du moteur, pour les ajouts sans dossier (extension,
    /// application) ; sans argument, l'affiche
    Dir {
        /// Nouveau dossier (existant)
        #[arg(conflicts_with = "reset")]
        path: Option<PathBuf>,
        /// Revenir au dossier « Téléchargements » du système
        #[arg(long)]
        reset: bool,
    },
    /// Files de téléchargement
    Queue {
        #[command(subcommand)]
        action: QueueAction,
    },
    /// Identifiants de sites (Basic, Digest, FTP, SFTP) : envoyés quand un serveur du site les
    /// demande ; le mot de passe va au coffre du système
    Login {
        #[command(subcommand)]
        action: LoginAction,
    },
    /// Notifications du moteur vers ntfy, Gotify ou un webhook : téléchargement terminé,
    /// échec, nouveautés d'un projet ou d'un flux, plus rien à télécharger, place manquante.
    /// Jamais d'adresse ni de chemin dans un message ; le jeton va au coffre du système
    Notify {
        #[command(subcommand)]
        action: Option<NotifyAction>,
    },
    /// Clés des serveurs SSH (SFTP) : acceptées, en attente ; accepter une clé relance les
    /// tâches qu'elle bloquait
    Hostkey {
        #[command(subcommand)]
        action: Option<HostkeyAction>,
    },
    /// Interface web distante : état, ouverture, adresse d'écoute
    Remote {
        #[command(subcommand)]
        action: Option<RemoteAction>,
    },
    /// Plugins d'hébergeurs : installer (permissions montrées d'abord), lister, retirer
    Plugin {
        #[command(subcommand)]
        action: PluginAction,
    },
    /// Jetons de l'interface distante (lecture, ajout ou contrôle ; jamais administration)
    Token {
        #[command(subcommand)]
        action: TokenAction,
    },
    /// Plages horaires d'une file et action de fin (veille, extinction)
    Schedule {
        #[command(subcommand)]
        action: ScheduleAction,
    },
    /// Moteur : démarrage, état, arrêt
    Engine {
        #[command(subcommand)]
        action: EngineAction,
    },
    /// Interroge un serveur : taille, plages acceptées, validateurs et nom du fichier
    Probe {
        /// Adresse HTTP ou HTTPS du fichier
        url: String,
    },
    /// Gestion d'une base de données du moteur
    Db {
        #[command(subcommand)]
        action: DbAction,
    },
    /// Sans moteur : exécute une tâche avec la bibliothèque (bancs, dépannage)
    Direct {
        /// Base de données utilisée directement (jamais celle d'un moteur en marche)
        #[arg(long, default_value = "auro.db")]
        db: PathBuf,
        /// Banc face à aria2 seulement : pas de SHA-256 du fichier fini (bibliothèque), pour
        /// ne mesurer que le transfert
        #[arg(long, hide = true)]
        no_file_sha256: bool,
        #[command(subcommand)]
        action: DirectAction,
    },
}

/// Options d'ajout d'une vidéo, communes à `video add` et `video get`.
#[derive(clap::Args)]
struct VideoArgs {
    /// Dossier de destination
    #[arg(short = 'o', long, default_value = ".")]
    dir: PathBuf,
    /// Dossier des téléchargements du moteur au lieu de -o : les règles de rangement
    /// y choisissent le dossier et le nom (auro rules)
    #[arg(long, conflicts_with = "dir")]
    auto: bool,
    /// Format à télécharger (identifiants de auro video info, ou sélecteur de yt-dlp :
    /// « 137+140 », « bv*[height<=720]+ba/b ») ; par défaut la meilleure image et le
    /// meilleur son
    #[arg(short = 'f', long)]
    format: Option<String>,
    /// Conteneur du fichier final (automatique sinon)
    #[arg(long, value_parser = ["mp4", "mkv", "webm"])]
    container: Option<String>,
    /// Langues des sous-titres, gardés à côté de la vidéo : « fr,en »
    #[arg(long = "subs", value_name = "LANGUES", value_delimiter = ',')]
    subtitles: Vec<String>,
    /// File (nom ou identifiant)
    #[arg(short = 'q', long)]
    queue: Option<String>,
    /// Limite de débit de la tâche (500K, 2M…)
    #[arg(short = 'l', long, value_name = "DÉBIT", value_parser = display::parse_limit)]
    limit: Option<Limit>,
    /// Liste de lecture : toutes ses vidéos (200 au plus), dans un sous-dossier à son nom
    #[arg(long, conflicts_with = "select")]
    all: bool,
    /// Liste de lecture : ses vidéos de ces rangs, « 1,3-5 » (montrés par auro video info)
    #[arg(long, value_name = "RANGS", value_parser = parse_selection)]
    select: Option<Selection>,
    /// Même si la vidéo est déjà dans la bibliothèque (sinon : sautée)
    #[arg(long)]
    force: bool,
}

impl VideoArgs {
    fn options(&self, paused: bool) -> remote::VideoOptions<'_> {
        remote::VideoOptions {
            dir: (!self.auto).then_some(self.dir.as_path()),
            format: self.format.as_deref(),
            container: self.container.as_deref(),
            subtitles: &self.subtitles,
            queue: self.queue.as_deref(),
            limit: self.limit.and_then(|l| l.0),
            paused,
            pick: match (&self.select, self.all) {
                (Some(s), _) => Some(remote::PlaylistPick::Ranks(&s.0)),
                (None, true) => Some(remote::PlaylistPick::All),
                (None, false) => None,
            },
            force: self.force,
        }
    }
}

#[derive(Subcommand)]
enum VideoAction {
    /// État de yt-dlp et ffmpeg ; avec --install, les télécharge depuis leurs
    /// publications officielles (signature et empreintes vérifiées)
    Tools {
        #[arg(long)]
        install: bool,
        /// Réinstaller même ce qui est déjà là (avec --install)
        #[arg(long, requires = "install")]
        force: bool,
    },
    /// Décrit une page de vidéo : titre, durée, sous-titres et formats proposés ; d'une
    /// liste de lecture, ses vidéos et leurs rangs (200 au plus)
    Info { page: String },
    /// Ajoute des vidéos au moteur, sans attendre ; d'une liste de lecture, celles de
    /// --all ou --select
    Add {
        /// Adresses des pages
        #[arg(required = true)]
        pages: Vec<String>,
        #[command(flatten)]
        args: VideoArgs,
        /// Ajouter en pause
        #[arg(long)]
        paused: bool,
    },
    /// Télécharge une vidéo et suit l'avancement (Ctrl-C la met en pause) ; d'une liste de
    /// lecture, celles de --all ou --select
    Get {
        page: String,
        #[command(flatten)]
        args: VideoArgs,
    },
}

/// Rangs de fichiers d'un torrent ou d'un Metalink.
#[derive(Clone)]
struct Selection(Vec<u32>);

/// Volume d'une copie de site (SPEC §7.18 ter) : une taille de 1 Mio à 20 Gio.
fn parse_volume(text: &str) -> Result<u64, String> {
    use auro_engine::site::run::{MAX_BYTES, MIN_BYTES};
    let bytes = parse_size(text)?;
    if (MIN_BYTES..=MAX_BYTES).contains(&bytes) {
        Ok(bytes)
    } else {
        Err(format!("{text} : de 1M à 20G"))
    }
}

/// Une taille : « 800000 », « 500K », « 2M », « 1.5G » (unités binaires).
fn parse_size(text: &str) -> Result<u64, String> {
    match display::parse_limit(text) {
        Ok(display::Limit(Some(bytes))) => Ok(bytes),
        _ => Err(format!(
            "taille illisible : {text} (exemples : 500K, 2M, 1G)"
        )),
    }
}

/// Texte à syntaxe de `auro history` (SPEC §7.23) : les arguments joints par des espaces,
/// lus par le moteur comme le champ de recherche de la page ; `None` sans argument.
fn search_text(args: &[String]) -> Option<String> {
    let text = args.join(" ");
    (!text.trim().is_empty()).then_some(text)
}

/// « 0,2-4 » : rangs et intervalles, sans doublon.
fn parse_selection(text: &str) -> Result<Selection, String> {
    let rank = |t: &str| {
        t.trim()
            .parse::<u32>()
            .map_err(|_| format!("rang invalide : {t}"))
    };
    let mut ranks = Vec::new();
    for part in text.split(',') {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (rank(a)?, rank(b)?);
                if a > b {
                    return Err(format!("intervalle à l'envers : {part}"));
                }
                if b - a >= 100_000 {
                    return Err(format!("intervalle trop grand : {part}"));
                }
                ranks.extend(a..=b);
            }
            None => ranks.push(rank(part)?),
        }
    }
    ranks.sort_unstable();
    ranks.dedup();
    Ok(Selection(ranks))
}

#[derive(Subcommand)]
enum QueueAction {
    /// Liste les files
    List,
    /// Crée une file
    Create {
        name: String,
        /// Tâches simultanées (3 par défaut)
        #[arg(long)]
        max_active: Option<u32>,
        /// Limite de débit de toute la file (500K, 2M…)
        #[arg(short = 'l', long, value_name = "DÉBIT", value_parser = display::parse_limit)]
        limit: Option<Limit>,
    },
    /// Modifie une file (nom ou identifiant)
    Update {
        queue: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        max_active: Option<u32>,
        /// Limite de débit de toute la file (500K, 2M…, ou « none »)
        #[arg(short = 'l', long, value_name = "DÉBIT", value_parser = display::parse_limit)]
        limit: Option<Limit>,
    },
}

#[derive(Subcommand)]
enum LoginAction {
    /// Liste les sites et leurs noms d'utilisateur (jamais les mots de passe)
    List,
    /// Enregistre ou modifie les identifiants d'un site. Le mot de passe est demandé sans
    /// écho ; il n'est jamais un argument, qui resterait dans l'historique du terminal
    Set {
        /// Site : exemple.org (ses sous-domaines compris, HTTP, FTP et SFTP), ou
        /// https://exemple.org/dossier, ftp://exemple.org, sftp://exemple.org
        site: String,
        #[arg(short = 'u', long)]
        username: String,
        /// Lire le mot de passe sur l'entrée standard (une ligne), pour un script
        #[arg(long, conflicts_with = "keep_password")]
        password_stdin: bool,
        /// Garder le mot de passe déjà enregistré (changer seulement le nom d'utilisateur)
        #[arg(long)]
        keep_password: bool,
        /// FTP : autoriser ce site sans chiffrement (serveur sans AUTH TLS) ; le mot de passe
        /// y passe alors en clair
        #[arg(long, conflicts_with = "require_tls")]
        allow_plain: bool,
        /// FTP : exiger de nouveau le chiffrement pour ce site (par défaut)
        #[arg(long)]
        require_tls: bool,
        /// SFTP : s'identifier par ce fichier de clé privée (OpenSSH, PEM, PuTTY) ; la phrase
        /// de passe est alors demandée à la place du mot de passe (vide si elle n'en a pas)
        #[arg(long, value_name = "FICHIER", conflicts_with = "no_key")]
        key: Option<PathBuf>,
        /// SFTP : ne plus utiliser de clé privée (un mot de passe est alors demandé)
        #[arg(long)]
        no_key: bool,
    },
    /// Retire les identifiants d'un site
    Remove { site: String },
}

#[derive(Subcommand)]
enum NotifyAction {
    /// Liste les destinations : service, adresse, événements, dernier envoi (sans le jeton)
    List,
    /// Ajoute une destination : ntfy (adresse du sujet, https://ntfy.sh/mon-sujet), gotify
    /// (adresse du serveur, jeton d'application obligatoire) ou webhook (POST JSON)
    Add {
        #[arg(value_parser = ["ntfy", "gotify", "webhook"])]
        kind: String,
        /// Adresse : https://, ou http:// vers le réseau local (avec un jeton)
        url: String,
        #[arg(long)]
        name: String,
        #[command(flatten)]
        options: NotifyOptions,
    },
    /// Modifie une destination (nom ou identifiant) ; ce qui n'est pas donné ne change pas
    Edit {
        target: String,
        /// Nouvelle adresse
        #[arg(long)]
        url: Option<String>,
        /// Nouveau nom
        #[arg(long)]
        rename: Option<String>,
        /// Effacer le jeton
        #[arg(long, conflicts_with_all = ["token", "token_stdin"])]
        no_token: bool,
        /// Messages avec les noms (contraire de --discreet)
        #[arg(long, conflicts_with = "discreet")]
        named: bool,
        /// Réactiver la destination
        #[arg(long, conflicts_with = "disabled")]
        enable: bool,
        #[command(flatten)]
        options: NotifyOptions,
    },
    /// Retire une destination (nom ou identifiant), et son jeton du coffre
    Remove { target: String },
    /// Envoie aussitôt un message d'essai à une destination (nom ou identifiant)
    Test { target: String },
}

/// Réglages communs à `auro notify add` et `auro notify edit`.
#[derive(clap::Args)]
struct NotifyOptions {
    /// Événements, séparés par des virgules : done (téléchargement terminé), failed (échec
    /// définitif), new (nouveautés d'un projet ou d'un flux), queue (plus rien à
    /// télécharger), disk (place manquante), suspect (fichier jugé suspect par l'antivirus),
    /// all, none. Par défaut à l'ajout : failed,new,disk,suspect
    #[arg(long, value_delimiter = ',', value_name = "ÉVÉNEMENTS")]
    events: Option<Vec<String>>,
    /// Demander le jeton, sans écho ; il n'est jamais un argument, qui resterait dans
    /// l'historique du terminal
    #[arg(long, conflicts_with = "token_stdin")]
    token: bool,
    /// Lire le jeton sur l'entrée standard (une ligne), pour un script
    #[arg(long)]
    token_stdin: bool,
    /// Discret : des nombres seulement, jamais un nom de fichier
    #[arg(long)]
    discreet: bool,
    /// Langue des messages
    #[arg(long, value_parser = ["fr", "en"])]
    lang: Option<String>,
    /// Désactiver la destination (gardée, sans envoi)
    #[arg(long)]
    disabled: bool,
}

#[derive(Subcommand)]
enum ProjectAction {
    /// Liste les projets : page, programme, prochain et dernier lancement
    List,
    /// Enregistre un projet : fichiers seuls (ceux que gardent -e, --regex, --min-size,
    /// --max-size ; tous sans filtre), ou copie du site avec --copy (fichiers aussi avec un
    /// filtre). Un nom déjà pris est refusé, sauf avec --replace
    Add(Box<ProjectArgs>),
    /// Lance un projet (nom ou identifiant) : sa copie mise à jour sur place, reprise ou
    /// créée ; avec --wait, la suit jusqu'à la fin (Ctrl-C la met en pause). Un flux est lu
    /// en arrière-plan ; avec --wait, attend la fin de sa lecture
    Run {
        project: String,
        #[arg(long)]
        wait: bool,
    },
    /// Supprime un projet (nom ou identifiant) ; sa tâche et ses fichiers restent
    Remove { project: String },
    /// Met en pause le programme d'un projet (nom ou identifiant) : il n'est plus lancé à
    /// son heure ; auro project run reste possible
    Pause { project: String },
    /// Reprend le programme d'un projet en pause ; son prochain lancement est recalculé
    Resume { project: String },
}

/// Groupes d'un fichier de réglages (SPEC §7.27).
const SETTINGS_GROUPS: [&str; 4] = ["engine", "rules", "accounts", "library"];

#[derive(Subcommand)]
enum SettingsAction {
    /// Écrit les réglages dans un fichier JSON neuf (aurodownloader-reglages-AAAA-MM-JJ.json
    /// dans le dossier courant par défaut ; « - » : la sortie standard)
    Export {
        #[arg(short = 'o', long, value_name = "FICHIER")]
        output: Option<PathBuf>,
        /// Groupes : engine (réglages, proxy, antivirus, files, plages horaires), rules
        /// (règles, projets), accounts (notifications, identifiants, clés SSH), library (tags
        /// et notes) ; tous par défaut
        #[arg(long, value_name = "GROUPES", value_delimiter = ',', value_parser = SETTINGS_GROUPS)]
        only: Vec<String>,
    },
    /// Importe un fichier de réglages par fusion, sans rien supprimer : montre l'aperçu ;
    /// avec --yes, importe. Les commandes de fin et un antivirus custom arrivent désactivés,
    /// les projets programmés en pause ; les mots de passe et jetons sont à saisir
    Import {
        file: PathBuf,
        /// Groupes importés (engine, rules, accounts, library) ; tous par défaut
        #[arg(long, value_name = "GROUPES", value_delimiter = ',', value_parser = SETTINGS_GROUPS)]
        only: Vec<String>,
        /// Importer après l'aperçu
        #[arg(long)]
        yes: bool,
    },
}

/// Un projet à enregistrer (`auro project add`).
#[derive(clap::Args)]
struct ProjectArgs {
    /// Adresse de la page de départ
    page: String,
    /// Nom du projet
    #[arg(long)]
    name: String,
    /// Dossier de destination ; celui des téléchargements du moteur par défaut
    #[arg(short = 'o', long)]
    dir: Option<PathBuf>,
    /// Copier le site pour la navigation hors ligne (pages, images, styles…), plutôt
    /// que les fichiers seuls
    #[arg(long)]
    copy: bool,
    /// Fichiers seuls : les ranger sous <hôte>/<chemin>, plutôt qu'à plat
    #[arg(long, conflicts_with = "copy")]
    tree: bool,
    /// Niveau le plus profond (1 à 5) : 1, la page et les pages qu'elle cite
    #[arg(long, value_name = "NIVEAU", default_value_t = 1,
          value_parser = clap::value_parser!(u8).range(1..=5))]
    depth: u8,
    /// Pages lues au plus (200 par défaut, 2000 au plus)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=2000))]
    max_pages: Option<u32>,
    /// Pages à ne pas ouvrir, expression régulière sur l'adresse ; par défaut les pages
    /// de déconnexion et les liens de tri des listes de dossiers ; « '' » : aucune
    #[arg(long, value_name = "EXPRESSION")]
    exclude: Option<String>,
    /// Seulement les pages sous le dossier de la page de départ
    #[arg(long)]
    same_folder: bool,
    /// Lire aussi les pages que robots.txt refuse aux robots
    #[arg(long)]
    ignore_robots: bool,
    /// Volume des pages et ressources d'une copie (1M à 20G, 1G par défaut)
    #[arg(long, value_name = "TAILLE", value_parser = parse_volume)]
    max_volume: Option<u64>,
    /// Fichiers gardés, par leurs extensions : « pdf,zip »
    #[arg(
        short = 'e',
        long = "ext",
        value_name = "EXTENSIONS",
        value_delimiter = ','
    )]
    extensions: Vec<String>,
    /// Fichiers gardés : expression régulière que leur adresse doit contenir
    #[arg(long, value_name = "EXPRESSION")]
    regex: Option<String>,
    /// Taille minimale d'un fichier gardé (500K, 2M, 1G) ; une taille inconnue l'écarte
    #[arg(long, value_name = "TAILLE", value_parser = parse_size)]
    min_size: Option<u64>,
    /// Taille maximale d'un fichier gardé ; une taille inconnue l'écarte
    #[arg(long, value_name = "TAILLE", value_parser = parse_size)]
    max_size: Option<u64>,
    /// File (nom ou identifiant)
    #[arg(short = 'q', long)]
    queue: Option<String>,
    /// Lancer à cette heure (HH:MM, heure de la machine du moteur) ; sans --days, une
    /// seule fois. Un lancement manqué (machine éteinte) se fait au démarrage suivant
    #[arg(long, value_name = "HH:MM")]
    at: Option<String>,
    /// Jours du programme : « 1-5 », « 6,7 » ou « tous » (1 : lundi, 7 : dimanche)
    #[arg(long, value_parser = parse_days, requires = "at")]
    days: Option<Days>,
    /// Lancer à intervalle, compté depuis le dernier lancement : « 30m », « 2h », « 1h30 »
    /// (15 minutes à 7 jours), à la place de --at
    #[arg(long, value_name = "DURÉE", value_parser = parse_every, conflicts_with = "at")]
    every: Option<u32>,
    /// Nouveaux fichiers seulement : un fichier pris par un lancement précédent n'est
    /// jamais redemandé, même changé sur le site (surveiller une page)
    #[arg(long, conflicts_with = "copy")]
    new_only: bool,
    /// Flux RSS, Atom ou podcast : chaque fichier de ses éléments nouveaux (pièces jointes,
    /// sinon lien gardé par -e) devient une tâche, « date titre.ext », dans un sous-dossier
    /// au nom du projet ; une page qui annonce son flux est suivie
    #[arg(long, conflicts_with_all = ["copy", "tree", "new_only"])]
    feed: bool,
    /// Flux : éléments pris au premier passage, les plus récents (0 à 100, 5 par défaut) ;
    /// ensuite, seulement les nouveaux
    #[arg(long, value_name = "N", requires = "feed",
          value_parser = clap::value_parser!(u32).range(0..=100))]
    first: Option<u32>,
    /// Flux de vidéos : le lien de chaque élément nouveau (la page de la vidéo) est confié à
    /// yt-dlp, « date titre », 10 vidéos au plus par passage et --first de 0 à 10 (Windows et
    /// Linux) ; la page d'une chaîne qui annonce son flux est suivie
    #[arg(long, requires = "feed",
          conflicts_with_all = ["extensions", "regex", "min_size", "max_size"])]
    video: bool,
    /// Vidéos : plafond de qualité, best (par défaut), 1080, 720, 480 ou audio (son seul)
    #[arg(long, value_name = "QUALITÉ", requires = "video",
          value_parser = ["best", "1080", "720", "480", "audio"])]
    quality: Option<String>,
    /// Vidéos : langues des sous-titres gardés à côté de chaque vidéo : « fr,en »
    #[arg(
        long,
        value_name = "LANGUES",
        requires = "video",
        value_delimiter = ','
    )]
    subs: Vec<String>,
    /// Vidéos : expression cherchée dans le titre de chaque élément, sans casse ; les autres
    /// sont ignorés
    #[arg(long, value_name = "EXPRESSION", requires = "video")]
    title: Option<String>,
    /// Remplacer le projet de ce nom (sa tâche et ses lancements restent)
    #[arg(long)]
    replace: bool,
}

/// Un intervalle en minutes : « 45m », « 2h », « 1h30 », « 3j » ou « 3d » ; 15 minutes à
/// 7 jours (F-47).
/// Événements de `--events` (SPEC §7.24) : noms courts ou du protocole, `all`, `none`.
fn notify_events(names: &[String]) -> Result<Vec<&'static str>, String> {
    const ALL: [&str; 7] = [
        "completed",
        "failed",
        "newItems",
        "queueDone",
        "diskFull",
        "suspect",
        "tidied",
    ];
    let mut found = Vec::new();
    for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
        let event = match name {
            "all" => {
                found.extend(ALL);
                continue;
            }
            "none" => continue,
            "done" | "completed" => "completed",
            "failed" => "failed",
            "new" | "newItems" => "newItems",
            "queue" | "queueDone" => "queueDone",
            "disk" | "diskFull" => "diskFull",
            "suspect" => "suspect",
            "tidy" | "tidied" => "tidied",
            other => {
                return Err(format!(
                    "événement inconnu : {other} (done, failed, new, queue, disk, suspect, \
                     tidy, all, none)"
                ));
            }
        };
        found.push(event);
    }
    found.sort_by_key(|e| ALL.iter().position(|a| a == e));
    found.dedup();
    Ok(found)
}

/// Paramètres de `notify.set` tirés des réglages communs ; le jeton est demandé ici.
fn notify_params(options: &NotifyOptions) -> Result<serde_json::Value> {
    let mut params = json!({});
    if let Some(events) = &options.events {
        params["events"] = json!(notify_events(events).map_err(anyhow::Error::msg)?);
    }
    if options.token || options.token_stdin {
        params["token"] = json!(match options.token_stdin {
            true => display::read_line_stdin()?,
            false => rpassword::prompt_password("Jeton : ").context("lecture du jeton")?,
        });
    }
    if options.discreet {
        params["discreet"] = json!(true);
    }
    if let Some(lang) = &options.lang {
        params["language"] = json!(lang);
    }
    if options.disabled {
        params["enabled"] = json!(false);
    }
    Ok(params)
}

fn parse_every(text: &str) -> Result<u32, String> {
    let wrong = || format!("intervalle attendu : 30m, 2h, 1h30 ou 1j, pas « {text} »");
    let text = text.trim().to_lowercase();
    let mut minutes: u64 = 0;
    let mut number = String::new();
    let mut last_unit = None;
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let value: u64 = number.parse().map_err(|_| wrong())?;
        number.clear();
        let unit = match c {
            'm' => 1,
            'h' => 60,
            'j' | 'd' => 24 * 60,
            _ => return Err(wrong()),
        };
        minutes = minutes.saturating_add(value.saturating_mul(unit));
        last_unit = Some(unit);
    }
    if !number.is_empty() {
        // « 1h30 » : les minutes après les heures ; un nombre seul n'a pas d'unité.
        let value: u64 = number.parse().map_err(|_| wrong())?;
        match last_unit {
            Some(60) => minutes = minutes.saturating_add(value),
            _ => return Err(wrong()),
        }
    }
    let (min, max) = (
        auro_engine::store::projects::MIN_EVERY,
        auro_engine::store::projects::MAX_EVERY,
    );
    match u32::try_from(minutes) {
        Ok(m) if (min..=max).contains(&m) => Ok(m),
        _ => Err(format!("intervalle de {min} minutes à 7 jours")),
    }
}

#[derive(Subcommand)]
enum HostkeyAction {
    /// Clés acceptées et clés vues en attente d'une décision (par défaut)
    List,
    /// Accepte la clé en attente d'un serveur, après avoir vérifié son empreinte auprès de
    /// son administrateur ; les tâches qu'elle bloquait repartent
    Accept {
        /// Serveur : hôte ou hôte:port (22 par défaut)
        server: String,
        /// Empreinte montrée par `auro hostkey list` (SHA256:…)
        fingerprint: String,
    },
    /// Oublie la clé acceptée d'un serveur
    Remove {
        /// Serveur : hôte ou hôte:port (22 par défaut)
        server: String,
    },
}

#[derive(Subcommand)]
enum HistoryAction {
    /// Change les tags ou la note d'une entrée
    Edit {
        /// Entrée : son identifiant, ou ses derniers caractères (8 au moins, montrés après
        /// « # » dans la liste)
        id: String,
        /// Tags, séparés par des virgules ; remplacent les précédents (« » pour aucun)
        #[arg(long, value_delimiter = ',')]
        tags: Option<Vec<String>>,
        /// Note de l'entrée
        #[arg(long, conflicts_with = "clear_note")]
        note: Option<String>,
        /// Effacer la note
        #[arg(long)]
        clear_note: bool,
    },
    /// Le fichier d'une entrée a été déplacé hors d'AuroDownloader : son nouvel
    /// emplacement, accepté seulement si c'est le même fichier (empreinte, sinon taille)
    Locate {
        /// Entrée : son identifiant, ou ses derniers caractères (8 au moins)
        id: String,
        /// Le fichier, à son nouvel emplacement
        path: PathBuf,
    },
    /// Retire une entrée de la bibliothèque ; son fichier est gardé
    Remove {
        /// Entrée : son identifiant, ou ses derniers caractères (8 au moins)
        id: String,
    },
}

#[derive(Subcommand)]
enum ProxyAction {
    /// Réglages du proxy (par défaut) ; jamais le mot de passe
    Show,
    /// Le proxy du système (par défaut) : réglages Internet sous Windows, variables
    /// d'environnement ailleurs
    System,
    /// Aucun proxy : toujours en direct
    None,
    /// Un proxy choisi : http://hôte:port, https://…, socks5://… ou socks5h://… (le proxy
    /// résout alors les noms). Les torrents n'y passent jamais. Avec --user, le mot de passe
    /// est demandé sans écho et rangé au coffre du système
    Manual {
        url: String,
        /// Hôtes joints en direct, séparés par des virgules (localhost,.lan,192.168.0.0/16)
        #[arg(long, value_delimiter = ',', value_name = "HÔTES")]
        except: Vec<String>,
        #[arg(short = 'u', long)]
        user: Option<String>,
        /// Lire le mot de passe sur l'entrée standard (une ligne), pour un script
        #[arg(long, requires = "user", conflicts_with = "keep_password")]
        password_stdin: bool,
        /// Garder le mot de passe déjà enregistré
        #[arg(long, requires = "user")]
        keep_password: bool,
    },
}

#[derive(Subcommand)]
enum ScanAction {
    /// Réglages de l'analyse (par défaut)
    Show,
    /// Choisit l'antivirus : defender (Windows), clamav (clamdscan, sinon clamscan), custom
    /// (--exec et --arg ; code 0 : sain, 1 : suspect), ou none
    Use {
        #[arg(value_parser = ["defender", "clamav", "custom", "none"])]
        antivirus: String,
        /// Programme de l'antivirus custom, en chemin absolu (jamais un script .bat ou .cmd)
        #[arg(long, value_name = "PROGRAMME")]
        exec: Option<String>,
        /// Argument du programme, à répéter : {chemin}, {dossier}, {nom}
        #[arg(
            long = "arg",
            value_name = "ARGUMENT",
            requires = "exec",
            allow_hyphen_values = true
        )]
        args: Vec<String>,
        /// Délai d'une analyse en secondes (60 à 7200 ; 600 par défaut)
        #[arg(long, value_name = "SECONDES")]
        timeout: Option<u32>,
    },
    /// Analyser chaque fichier fini, avant la commande de fin de sa règle (pas les copies de
    /// sites) ; un fichier suspect finit marqué, jamais en échec
    On,
    /// Ne plus analyser chaque fichier fini (l'analyse à la demande reste possible)
    Off,
    /// Analyse maintenant le fichier d'une tâche terminée, ou d'une entrée de la
    /// bibliothèque (--history)
    Run {
        /// Identifiant de la tâche, ou de l'entrée avec --history
        #[arg(value_name = "ID")]
        id: String,
        #[arg(long)]
        history: bool,
    },
    /// Essaie l'antivirus réglé sur un petit fichier sain écrit par le moteur, puis effacé :
    /// il doit répondre « sain » (aucun fichier EICAR)
    Test,
    /// Range au coffre du système la clé de l'interface de VirusTotal (compte de
    /// l'utilisateur), demandée sans écho ; --clear la retire
    Key {
        /// Lire la clé sur l'entrée standard (une ligne), pour un script
        #[arg(long, conflicts_with = "clear")]
        key_stdin: bool,
        /// Retirer la clé du coffre
        #[arg(long)]
        clear: bool,
    },
    /// Cherche sur VirusTotal l'empreinte SHA-256 du fichier d'une tâche terminée, ou d'une
    /// entrée de la bibliothèque (--history) ; seule l'empreinte part, jamais le fichier
    Virustotal {
        /// Identifiant de la tâche, ou de l'entrée avec --history
        #[arg(value_name = "ID")]
        id: String,
        #[arg(long)]
        history: bool,
    },
}

#[derive(Subcommand)]
enum TidyAction {
    /// Fichiers à venir et rangements des 30 derniers jours (par défaut)
    Show {
        /// Sortie JSON
        #[arg(long)]
        json: bool,
    },
    /// Garde un fichier où il est : la règle ne s'en occupera plus
    Keep {
        /// Identifiant donné par auro tidy, ou celui de la tâche
        id: String,
    },
}

#[derive(Subcommand)]
enum RulesAction {
    /// Les règles, dans leur ordre (par défaut)
    Show,
    /// Ajoute une règle (à la fin, ou au rang --at). Critères facultatifs, tous requis ;
    /// sans critère, la règle prend toute tâche
    Add(Box<RuleArgs>),
    /// Retire une règle (rang, identifiant ou nom)
    Remove { rule: String },
    /// Active une règle
    Enable { rule: String },
    /// Désactive une règle
    Disable { rule: String },
    /// Change le rang d'une règle (1 : la première)
    Move { rule: String, rank: usize },
}

/// Une règle à ajouter (`auro rules add`).
#[derive(clap::Args)]
struct RuleArgs {
    /// Nom de la règle
    #[arg(long)]
    name: Option<String>,
    /// Types de fichier : compressed, documents, images, music, programs, video,
    /// other, ou extensions (iso,pdf), séparés par des virgules
    #[arg(long = "type", value_delimiter = ',', value_name = "TYPES")]
    types: Vec<String>,
    /// Domaines du site (sous-domaines compris), séparés par des virgules
    #[arg(long = "domain", value_delimiter = ',', value_name = "DOMAINES")]
    domains: Vec<String>,
    /// Expression régulière sur l'adresse ((?i) pour ignorer la casse)
    #[arg(long, value_name = "EXPRESSION")]
    url_regex: Option<String>,
    /// Expression régulière sur le nom du fichier
    #[arg(long, value_name = "EXPRESSION")]
    name_regex: Option<String>,
    /// Dossier : absolu, ou relatif au dossier des téléchargements (Vidéos/Séries)
    #[arg(short = 'o', long, value_name = "DOSSIER")]
    folder: Option<String>,
    /// Modèle de nom : {nom}, {ext}, {hôte}, {date} (ou {name}, {host}) ; pas pour un
    /// torrent
    #[arg(long, value_name = "MODÈLE")]
    rename: Option<String>,
    /// Commande de fin : un programme en chemin absolu, lancé sans shell quand la tâche
    /// est terminée (Windows et Linux)
    #[arg(long, value_name = "PROGRAMME")]
    exec: Option<String>,
    /// Argument de la commande, à répéter : {chemin}, {dossier}, {nom}, {taille},
    /// {sha256}, {id}, {extrait} (dossier ou fichier extrait par --extract)
    #[arg(
        long = "arg",
        value_name = "ARGUMENT",
        requires = "exec",
        allow_hyphen_values = true
    )]
    args: Vec<String>,
    /// Délai de la commande en secondes (600 par défaut) : au-delà, la tâche échoue
    #[arg(long, value_name = "SECONDES", requires = "exec")]
    timeout: Option<u32>,
    /// Extrait l'archive téléchargée à côté d'elle, avant la commande (ZIP, 7z, TAR,
    /// fichier compressé ; RAR non) ; une archive protégée ou une bombe est refusée
    #[arg(long)]
    extract: bool,
    /// Met l'archive à la corbeille après son extraction (pas un torrent)
    #[arg(long, requires = "extract")]
    trash_archive: bool,
    /// Range le fichier N jours après sa fin (1 à 3650), avec --archive-to ou --then-trash ;
    /// seulement les téléchargements finis ensuite, et les fichiers restés inchangés
    #[arg(long, value_name = "N", requires = "tidy_to")]
    after_days: Option<u32>,
    /// Après ces jours, le déplace vers ce dossier : absolu, ou relatif au dossier des
    /// téléchargements
    #[arg(
        long,
        value_name = "DOSSIER",
        requires = "after_days",
        group = "tidy_to"
    )]
    archive_to: Option<String>,
    /// Après ces jours, le met à la corbeille
    #[arg(long, requires = "after_days", group = "tidy_to")]
    then_trash: bool,
    /// Rang de la nouvelle règle (1 : la première)
    #[arg(long)]
    at: Option<usize>,
    /// Ajoutée désactivée
    #[arg(long)]
    disabled: bool,
}

#[derive(Subcommand)]
enum RemoteAction {
    /// État : réglages et écoute (par défaut)
    Status,
    /// Ouvre l'interface distante (127.0.0.1:7380 par défaut ; hors de la boucle locale, en
    /// TLS, avec un certificat fabriqué par le moteur ou fourni)
    Enable {
        /// Adresse et port d'écoute : 127.0.0.1:7380 (cette machine seulement),
        /// 0.0.0.0:7380 (toutes ses adresses, en TLS), 192.168.1.20:7380…
        #[arg(long)]
        listen: Option<String>,
    },
    /// Noms ajoutés, acceptés et portés par le certificat fabriqué (nom DNS ou adresse IP)
    Hosts {
        /// Les noms (remplacent les précédents)
        #[arg(required_unless_present = "clear")]
        names: Vec<String>,
        /// Aucun nom ajouté
        #[arg(long, conflicts_with = "names")]
        clear: bool,
    },
    /// Certificat de l'écoute en TLS : fourni (fichiers PEM), ou celui fabriqué par le
    /// moteur
    Cert {
        /// Certificat (chaîne PEM)
        #[arg(long, requires = "key", conflicts_with = "generated")]
        file: Option<String>,
        /// Sa clé privée (PEM), lue par le moteur à chaque ouverture, jamais copiée
        #[arg(long, requires = "file")]
        key: Option<String>,
        /// Revenir au certificat fabriqué par le moteur
        #[arg(long, required_unless_present = "file")]
        generated: bool,
    },
    /// Ferme l'interface distante ; ses connexions se ferment
    Disable,
    /// Réseau interne pour les tâches des jetons (adresses privées, boucle locale) : on ou off
    AllowPrivate {
        #[arg(value_parser = ["on", "off"])]
        value: String,
    },
}

#[derive(Subcommand)]
enum PluginAction {
    /// Montre un plugin (fichier .wasm) : pages, domaines demandés, empreinte ; l'installe
    /// avec --yes
    Install {
        file: PathBuf,
        /// Accepter ces permissions et installer
        #[arg(long)]
        yes: bool,
    },
    /// Liste les plugins installés et leurs permissions
    List,
    /// Retire un plugin, avec son fichier
    Remove { plugin: String },
    /// Active un plugin
    Enable { plugin: String },
    /// Désactive un plugin (gardé, mais plus utilisé)
    Disable { plugin: String },
    /// Montre les liens qu'un plugin trouve sur une page, numérotés
    Resolve { page: String },
    /// Ajoute des liens d'une page par son plugin (tous, ou ceux de --select)
    Add {
        page: String,
        /// Dossier de destination
        #[arg(short = 'o', long, default_value = ".")]
        dir: PathBuf,
        /// Liens à ajouter : « 0,2-4 » (rangs montrés par auro plugin resolve)
        #[arg(long, value_name = "RANGS", value_parser = parse_selection)]
        select: Option<Selection>,
        /// Ajouter en pause
        #[arg(long)]
        paused: bool,
        /// Même si un lien est déjà dans la bibliothèque (sinon : sauté)
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum TokenAction {
    /// Crée un jeton et l'affiche, une seule fois
    Create {
        /// Nom du jeton (l'appareil qui s'en servira)
        name: String,
        /// read : voir ; add : ajouter seulement ; control : tout piloter, sauf les réglages
        #[arg(long, default_value = "control", value_parser = ["read", "add", "control"])]
        scope: String,
    },
    /// Liste les jetons (jamais leur valeur)
    List,
    /// Révoque un jeton (identifiant ou nom) : ses sessions et ses connexions se ferment
    Revoke { token: String },
}

#[derive(Subcommand)]
enum ScheduleAction {
    /// Liste les planifications : plages, ouverture, action de fin, files
    List,
    /// Donne à une file une plage horaire, qui remplace sa planification
    Set {
        /// Jours : « 1-5 », « 6,7 » ou « tous » (1 : lundi, 7 : dimanche)
        #[arg(long, value_parser = parse_days)]
        days: Days,
        /// Début de la plage, HH:MM
        #[arg(long, value_name = "HH:MM")]
        from: String,
        /// Fin de la plage, HH:MM ; avant le début, la plage passe minuit
        #[arg(long, value_name = "HH:MM")]
        to: String,
        /// File (nom ou identifiant ; la principale par défaut)
        #[arg(short = 'q', long)]
        queue: Option<String>,
        /// Quand la file n'a plus rien à télécharger : none, sleep (veille) ou
        /// shutdown (extinction), annoncée 60 s avant
        #[arg(long, default_value = "none", value_parser = ["none", "sleep", "shutdown"])]
        then: String,
    },
    /// Retire la planification d'une file : elle télécharge à toute heure
    Clear {
        /// File (nom ou identifiant ; la principale par défaut)
        #[arg(short = 'q', long)]
        queue: Option<String>,
    },
    /// Annule l'action de fin annoncée (veille, extinction)
    Cancel,
}

/// Jours de la semaine d'une plage, de 1 (lundi) à 7 (dimanche).
#[derive(Clone)]
struct Days(Vec<u8>);

fn parse_days(text: &str) -> Result<Days, String> {
    if matches!(text, "tous" | "all") {
        return Ok(Days((1..=7).collect()));
    }
    let day = |t: &str| {
        t.trim()
            .parse::<u8>()
            .ok()
            .filter(|d| (1..=7).contains(d))
            .ok_or_else(|| format!("jour invalide : {t} (1 : lundi … 7 : dimanche)"))
    };
    let mut days = Vec::new();
    for part in text.split(',') {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (day(a)?, day(b)?);
                if a > b {
                    return Err(format!("intervalle à l'envers : {part}"));
                }
                days.extend(a..=b);
            }
            None => days.push(day(part)?),
        }
    }
    days.sort_unstable();
    days.dedup();
    Ok(Days(days))
}

#[derive(Subcommand)]
enum EngineAction {
    /// Démarre le moteur s'il ne tourne pas
    Start {
        /// Base du moteur (par défaut, dans le dossier de données de l'utilisateur)
        #[arg(long, value_name = "FICHIER")]
        db: Option<PathBuf>,
    },
    /// Indique si le moteur tourne, et l'état de ses tâches
    Status,
    /// Arrête le moteur ; les tâches en cours repartiront au prochain démarrage
    Stop,
}

#[derive(Subcommand)]
enum DbAction {
    /// Crée la base ou la met à jour vers le dernier schéma
    Migrate {
        /// Chemin du fichier de base de données
        path: PathBuf,
    },
}

#[derive(Subcommand)]
enum DirectAction {
    /// Télécharge un fichier (Ctrl-C met la tâche en pause)
    Get {
        url: String,
        #[arg(short = 'o', long, default_value = ".")]
        dir: PathBuf,
        #[arg(short = 'c', long, value_parser = connections())]
        connections: Option<u32>,
    },
    /// Reprend une tâche en pause, en échec ou interrompue
    Resume {
        task_id: String,
        #[arg(short = 'c', long, value_parser = connections())]
        connections: Option<u32>,
    },
    /// Liste les tâches de la base
    List,
}

/// Pile du fil qui exécute la commande.
const MAIN_STACK: usize = 8 << 20;

/// Code de sortie quand la sortie est fermée avant la fin (`auro history | head`) : celui
/// que donne un shell Unix à un programme arrêté par `SIGPIPE` (128 + 13).
const EXIT_CLOSED_OUTPUT: i32 = 141;

/// La panique de `println!` sur une sortie fermée (tuyau cassé) : `EPIPE` (32) sous Unix,
/// `ERROR_BROKEN_PIPE` (109) ou `ERROR_NO_DATA` (232) sous Windows. Une autre erreur
/// d'écriture (disque plein derrière `>`) garde son message.
fn closed_output(message: &str) -> bool {
    let Some(rest) = message.strip_prefix("failed printing to stdout: ") else {
        return false;
    };
    let codes: &[&str] = if cfg!(windows) {
        &["(os error 109)", "(os error 232)"]
    } else {
        &["(os error 32)"]
    };
    codes.iter().any(|code| rest.ends_with(code))
}

/// Sortie fermée : arrêt sans message, comme les outils Unix (audit de la phase 9, essai de
/// migration du 2026-12-17 ; jusque-là, une panique « Broken pipe »). Toute autre panique
/// passe au crochet d'origine.
fn quiet_on_closed_output() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("");
        if closed_output(message) {
            std::process::exit(EXIT_CLOSED_OUTPUT);
        }
        default(info);
    }));
}

/// Codes de sortie (audit C12) : 0 tout fait ; 1 erreur, ou une partie refusée ; 2 usage
/// (clap) ; 130 suivi arrêté par Ctrl-C ; 141 sortie fermée avant la fin.
fn main() -> std::process::ExitCode {
    quiet_on_closed_output();
    // Dans un fil à la pile plus grande : la description des commandes par clap dépasse,
    // en mode debug, le 1 Mio du fil principal de Windows (2026-11-26, options de
    // l'exploration d'un site).
    let outcome = std::thread::Builder::new()
        .name("auro".into())
        .stack_size(MAIN_STACK)
        .spawn(run)
        .map_err(anyhow::Error::from)
        .and_then(|thread| {
            thread
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        });
    match outcome {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) if e.is::<remote::Interrupted>() => std::process::ExitCode::from(130),
        Err(e) => {
            // Même forme que `main` qui rend un `Result` : la chaîne des causes.
            eprintln!("Error: {e:?}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let target = Target {
        endpoint: cli.endpoint.clone().unwrap_or_else(paths::endpoint),
        autostart: !cli.no_start,
        ca_cert: cli.ca_cert.clone(),
    };
    match cli.command {
        Command::Probe { url } => probe(&url, cli.ca_cert.as_deref()),
        Command::Db {
            action: DbAction::Migrate { path },
        } => {
            let conn = direct::open_db(&path)?;
            let version = auro_engine::store::current_version(&conn)?;
            println!("Base prête : {} (schéma version {version})", path.display());
            Ok(())
        }
        Command::Direct {
            db,
            no_file_sha256,
            action,
        } => {
            let client = http_client(cli.ca_cert.as_deref())?;
            let hash = !no_file_sha256;
            match action {
                DirectAction::Get {
                    url,
                    dir,
                    connections,
                } => direct::get(&db, &url, &dir, connections, hash, client),
                DirectAction::Resume {
                    task_id,
                    connections,
                } => direct::resume(&db, &task_id, connections, hash, client),
                DirectAction::List => direct::list(&db),
            }
        }
        // Fichier de cette machine : lu par la bibliothèque, sans moteur (SPEC §7.25).
        Command::Archive {
            target: file,
            file: None,
            all,
            json,
        } if is_local_file(&file) => archive_local(Path::new(&file), all, json),
        // Fichier de cette machine : extrait par la bibliothèque, sans moteur (SPEC §7.28).
        Command::Extract {
            target: Some(file),
            file: None,
            history: false,
            yes,
            password_stdin,
            no_password,
            trash,
            ..
        } if is_local_file(&file) => extract_local(
            Path::new(&file),
            yes,
            remote::PasswordMode::from_flags(password_stdin, no_password),
            trash,
        ),
        command => runtime()?.block_on(engine_command(command, &target)),
    }
}

/// Un fichier de cette machine, pas une adresse ni un identifiant de tâche.
fn is_local_file(text: &str) -> bool {
    !text.contains("://") && Path::new(text).is_file()
}

/// `auro archive <fichier>` : contenu lu sur place, sans moteur.
fn archive_local(path: &Path, all: bool, json: bool) -> Result<()> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let free = auro_engine::io::free_space(dir).ok();
    let listing = auro_engine::archive::list_file(path, free)
        .with_context(|| format!("contenu de {}", path.display()))?;
    remote::print_archive(&listing.to_json(usize::MAX), all, json)
}

/// `auro extract <fichier>` : extraction sur place, sans moteur (SPEC §7.28). Ctrl-C
/// l'annule et efface le dossier temporaire.
fn extract_local(
    path: &Path,
    yes: bool,
    password: remote::PasswordMode,
    trash: bool,
) -> Result<()> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use auro_engine::archive::{ArchiveError, Password};
    use auro_engine::extract::{self, ExtractError};

    // Avant toute lecture : l'archive ne part à la corbeille que si elle n'a pas changé.
    let stamp = extract::keep::Stamp::of_path(path);
    let plain = extract::Options {
        confirm: yes,
        ..extract::Options::default()
    };
    // La liste d'abord (SPEC §7.28, lot 2) : des fichiers chiffrés, ou une liste chiffrée,
    // font demander le mot de passe, vérifié avant toute écriture.
    let first = extract::check(path, &plain);
    let protected = match &first {
        Ok(listing) => listing.alerts.encrypted > 0,
        Err(e) => matches!(e, ExtractError::PasswordNeeded),
    };
    let (listing, opts) = if protected {
        let mut attempt = 1;
        loop {
            let Some(text) = password.next(attempt)? else {
                break (first.map_err(extract_error)?, plain);
            };
            let opts = extract::Options {
                password: Some(Password::from(text.as_str())),
                ..plain.clone()
            };
            match extract::check(path, &opts) {
                Ok(listing) => break (listing, opts),
                Err(ExtractError::Archive(ArchiveError::BadPassword)) => attempt += 1,
                Err(e) => return Err(extract_error(e)),
            }
        }
    } else {
        (first.map_err(extract_error)?, plain)
    };
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_owned(),
        _ => PathBuf::from("."),
    };
    let staging = extract::staging_dir(&dir, &format!("cli-{}", std::process::id()));
    std::fs::create_dir(&staging)
        .with_context(|| format!("dossier temporaire {}", staging.display()))?;
    let cancel = Arc::new(AtomicBool::new(false));
    let written = Arc::new(AtomicU64::new(0));
    let total = listing.total_size;
    let staged = runtime()?.block_on(async {
        let (cancel2, written2) = (Arc::clone(&cancel), Arc::clone(&written));
        let (archive, staging2) = (path.to_owned(), staging.clone());
        let mut work = tokio::task::spawn_blocking(move || {
            let progress = |n: u64| written2.store(n, Ordering::Relaxed);
            let ctl = extract::Control {
                cancel: &cancel2,
                progress: &progress,
            };
            extract::stage(&archive, &listing, &staging2, &opts, &ctl)
        });
        let mut status = display::Status::new();
        let line = |n: u64| match total {
            Some(t) => format!("Extraction : {} / {}", display::size(n), display::size(t)),
            None => format!("Extraction : {}", display::size(n)),
        };
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
        loop {
            tokio::select! {
                done = &mut work => {
                    status.show(&[line(written.load(Ordering::Relaxed))]);
                    status.finish();
                    break done.map_err(anyhow::Error::from);
                }
                _ = tokio::signal::ctrl_c() => cancel.store(true, Ordering::Relaxed),
                _ = tick.tick() => status.show(&[line(written.load(Ordering::Relaxed))]),
            }
        }
    })?;
    let staged = match staged {
        Ok(s) => s,
        Err(e) => {
            if let Err(d) = extract::discard(&staging) {
                eprintln!("dossier temporaire laissé ({}) : {d}", staging.display());
            }
            return Err(extract_error(e));
        }
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dest = extract::place(&staging, &staged, &dir, &name).map_err(extract_error)?;
    println!("Extrait : {}", dest.display());
    let report = staged.report.to_json();
    print!("{}", remote::extract_report_text(&report));
    if trash {
        // Corbeille du système, ou dossier d'essai d'`AURO_FAKE_TRASH` (SPEC §7.28, lot 3) ;
        // un échec garde l'archive sans faire échouer l'extraction.
        let archive = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        // Gardée aussi si des entrées n'ont pas été extraites, ou si elle a changé (Q1, Q5).
        let now = extract::keep::Stamp::of_path(&archive);
        if let Some(kept) = extract::keep::kept(Some(&report), stamp, now) {
            println!("Archive gardée : {kept}.");
        } else {
            match auro_engine::recycle::Recycle::from_env().put(&archive) {
                Ok(()) => println!("Archive mise à la corbeille."),
                Err(e) => println!("Archive gardée : {e}"),
            }
        }
    }
    Ok(())
}

/// Erreur d'une extraction, avec son code (SPEC §7.28).
fn extract_error(e: auro_engine::extract::ExtractError) -> anyhow::Error {
    use auro_engine::archive::ArchiveError;
    use auro_engine::extract::ExtractError;
    match e {
        ExtractError::Confirm(bomb) => {
            let why = match bomb {
                auro_engine::archive::Bomb::Ratio => "plus de 100 fois la taille de l'archive",
                auro_engine::archive::Bomb::EntryRatio => {
                    "un fichier à plus de 1 000 fois sa taille compressée"
                }
                auro_engine::archive::Bomb::FreeSpace => "plus grande que la place libre",
            };
            anyhow::anyhow!(
                "bombe de décompression signalée ({why}) : --yes pour extraire quand même [EXTRACT_CONFIRM]"
            )
        }
        ExtractError::PasswordNeeded => {
            anyhow::anyhow!("{} [EXTRACT_PASSWORD_NEEDED]", remote::PASSWORD_NEEDED)
        }
        ExtractError::Failed { cause, detail } => {
            anyhow::anyhow!("{detail} [EXTRACT_FAILED : {cause}]")
        }
        ExtractError::Canceled => anyhow::anyhow!("extraction annulée"),
        ExtractError::Archive(ArchiveError::Unsupported(what)) => {
            anyhow::anyhow!("{what} [ARCHIVE_UNSUPPORTED]")
        }
        ExtractError::Archive(ArchiveError::Damaged(what)) => {
            anyhow::anyhow!("archive abîmée : {what} [ARCHIVE_DAMAGED]")
        }
        ExtractError::Archive(ArchiveError::BadPassword) => {
            anyhow::anyhow!("mot de passe faux, ou fichier chiffré abîmé [EXTRACT_BAD_PASSWORD]")
        }
        ExtractError::Archive(other) => anyhow::Error::from(other),
    }
}

async fn engine_command(command: Command, target: &Target) -> Result<()> {
    match command {
        Command::Get {
            url,
            dir,
            auto,
            connections,
            queue,
            limit,
            headers,
            checksum,
            mirrors,
            select,
            force,
        } => {
            let opts = AddOptions {
                dir: (!auto).then_some(dir.as_path()),
                connections,
                queue: queue.as_deref(),
                limit: limit.and_then(|l| l.0),
                paused: false,
                headers: &headers,
                checksum: checksum.as_ref(),
                mirrors: &mirrors,
                select: select.as_ref().map(|s| s.0.as_slice()),
                no_plugin: false,
                force,
            };
            remote::get(target, remote::NewTask::File(&url, &opts)).await
        }
        Command::Site {
            page,
            dir,
            depth,
            max_pages,
            exclude,
            same_folder,
            ignore_robots,
            max_volume,
            extensions,
            regex,
            min_size,
            max_size,
            no_sizes,
            connections,
            queue,
            limit,
            paused,
        } => {
            let regex = regex
                .map(|r| regex::Regex::new(&r))
                .transpose()
                .context("--regex : expression illisible")?;
            let extensions = links::extensions(&extensions);
            // Sans filtre, aucun fichier, et aucune exploration avant l'ajout (SPEC §7.18 ter).
            let chosen = !extensions.is_empty()
                || regex.is_some()
                || min_size.is_some()
                || max_size.is_some();
            let files = chosen.then(|| links::Filters {
                extensions,
                regex,
                min_size,
                max_size,
                all: false,
            });
            let opts = remote::SiteOptions {
                dir: &dir,
                crawl: links::Crawl {
                    depth,
                    max_pages,
                    exclude: exclude.unwrap_or_else(|| {
                        auro_engine::linkscan::crawl::DEFAULT_EXCLUDE.to_owned()
                    }),
                    same_folder,
                    ignore_robots,
                    tree: false,
                },
                max_volume,
                files,
                no_sizes,
                connections,
                queue: queue.as_deref(),
                limit: limit.and_then(|l| l.0),
                paused,
            };
            remote::get(target, remote::NewTask::Site(&page, &opts)).await
        }
        Command::Video {
            action: VideoAction::Get { page, args },
        } => {
            let opts = args.options(false);
            remote::get(target, remote::NewTask::Video(&page, &opts)).await
        }
        Command::Project {
            action:
                ProjectAction::Run {
                    project,
                    wait: true,
                },
        } => remote::get(target, remote::NewTask::Project(&project)).await,
        Command::Engine { action } => engine(action, target).await,
        command => {
            let mut rpc = client::connect(target).await?;
            match command {
                Command::Add {
                    urls,
                    dir,
                    auto,
                    connections,
                    queue,
                    limit,
                    paused,
                    headers,
                    checksum,
                    mirrors,
                    select,
                    no_plugin,
                    force,
                } => {
                    if checksum.is_some() && urls.len() > 1 {
                        bail!("--checksum : une seule adresse, l'empreinte est celle d'un fichier");
                    }
                    if !mirrors.is_empty() && urls.len() > 1 {
                        bail!("--mirror : une seule adresse, les miroirs sont ceux d'un fichier");
                    }
                    let opts = AddOptions {
                        dir: (!auto).then_some(dir.as_path()),
                        connections,
                        queue: queue.as_deref(),
                        limit: limit.and_then(|l| l.0),
                        paused,
                        headers: &headers,
                        checksum: checksum.as_ref(),
                        mirrors: &mirrors,
                        select: select.as_ref().map(|s| s.0.as_slice()),
                        no_plugin,
                        force,
                    };
                    remote::add(&mut rpc, &urls, &opts).await
                }
                Command::List { states, queue } => {
                    remote::list(&mut rpc, &states, queue.as_deref()).await
                }
                Command::Pause { task_ids } => {
                    remote::act(&mut rpc, "task.pause", &task_ids, json!({})).await
                }
                Command::Resume { task_ids } => {
                    remote::act(&mut rpc, "task.resume", &task_ids, json!({})).await
                }
                Command::Cancel {
                    task_ids,
                    delete_files,
                } => {
                    let extra = json!({"deleteFiles": delete_files});
                    remote::act(&mut rpc, "task.cancel", &task_ids, extra).await
                }
                Command::Remove {
                    task_ids,
                    delete_files,
                } => {
                    let extra = json!({"deleteFiles": delete_files});
                    remote::act(&mut rpc, "task.remove", &task_ids, extra).await
                }
                Command::Restart {
                    task_ids,
                    delete_files,
                } => {
                    let extra = json!({"deleteFiles": delete_files});
                    remote::act(&mut rpc, "task.restart", &task_ids, extra).await
                }
                Command::Move { task_id, dir, name } => {
                    remote::relocate(&mut rpc, &task_id, dir.as_deref(), name.as_deref()).await
                }
                Command::Refresh { task_id, url } => match url {
                    Some(url) => remote::refresh(&mut rpc, &task_id, &url).await,
                    None => remote::await_link(&mut rpc, &task_id).await,
                },
                Command::Mirror { task_id, url } => match url {
                    Some(url) => remote::add_mirror(&mut rpc, &task_id, &url).await,
                    None => remote::sources(&mut rpc, &task_id).await,
                },
                // `--clear` exclut une empreinte : sans elle, c'est un retrait.
                Command::Checksum {
                    task_id, checksum, ..
                } => remote::set_checksum(&mut rpc, &task_id, checksum.as_ref()).await,
                Command::Watch { task_ids } => remote::watch(&mut rpc, &task_ids).await,
                Command::Metalink { source } => remote::metalink(&mut rpc, &source).await,
                Command::Links {
                    source,
                    extensions,
                    regex,
                    min_size,
                    max_size,
                    all,
                    no_sizes,
                    add,
                    dir,
                    paused,
                    force,
                    depth,
                    max_pages,
                    exclude,
                    same_folder,
                    ignore_robots,
                    tree,
                } => {
                    let regex = regex
                        .map(|r| regex::Regex::new(&r))
                        .transpose()
                        .context("--regex : expression illisible")?;
                    let filters = links::Filters {
                        extensions: links::extensions(&extensions),
                        regex,
                        min_size,
                        max_size,
                        all,
                    };
                    let crawl = depth.map(|depth| links::Crawl {
                        depth,
                        max_pages,
                        exclude: exclude.unwrap_or_else(|| {
                            auro_engine::linkscan::crawl::DEFAULT_EXCLUDE.to_owned()
                        }),
                        same_folder,
                        ignore_robots,
                        tree,
                    });
                    let opts = links::LinksOptions {
                        source: &source,
                        filters,
                        crawl,
                        no_sizes,
                        add: add.then_some(dir.as_path()),
                        paused,
                        force,
                    };
                    links::links(&mut rpc, opts).await
                }
                Command::Files { task_id, select } => {
                    let select = select.as_ref().map(|s| s.0.as_slice());
                    remote::files(&mut rpc, &task_id, select).await
                }
                Command::Limit {
                    rate,
                    task,
                    queue,
                    upload,
                } => {
                    let to = match (task.as_deref(), queue.as_deref(), upload) {
                        (_, _, true) => remote::LimitOf::Upload,
                        (Some(t), _, _) => remote::LimitOf::Task(t),
                        (None, Some(q), _) => remote::LimitOf::Queue(q),
                        (None, None, false) => remote::LimitOf::Global,
                    };
                    remote::limit(&mut rpc, to, rate).await
                }
                Command::Config { key, value } => {
                    remote::config(&mut rpc, key.as_deref(), value.as_deref()).await
                }
                Command::Video { action } => match action {
                    VideoAction::Tools { install, force } => {
                        video::tools(&mut rpc, install, force).await
                    }
                    VideoAction::Info { page } => video::info(&mut rpc, &page).await,
                    VideoAction::Add {
                        pages,
                        args,
                        paused,
                    } => remote::video_add(&mut rpc, &pages, &args.options(paused)).await,
                    VideoAction::Get { .. } => unreachable!("suivie à part"),
                },
                Command::History {
                    action,
                    query,
                    tag,
                    types,
                    site,
                    min_size,
                    max_size,
                    since,
                    states,
                    duplicates,
                    csv,
                    clear,
                } => match (action, clear) {
                    (Some(HistoryAction::Locate { id, path }), _) => {
                        remote::history_locate(&mut rpc, &id, &path).await
                    }
                    (Some(HistoryAction::Remove { id }), _) => {
                        remote::history_remove(&mut rpc, &id).await
                    }
                    (
                        Some(HistoryAction::Edit {
                            id,
                            tags,
                            note,
                            clear_note,
                        }),
                        _,
                    ) => {
                        let note = match (note, clear_note) {
                            (Some(text), _) => Some(Some(text)),
                            (None, true) => Some(None),
                            (None, false) => None,
                        };
                        remote::history_edit(&mut rpc, &id, tags, note).await
                    }
                    (None, true) => remote::clear_history(&mut rpc).await,
                    (None, false) => {
                        let filters = remote::HistoryFilters {
                            search: search_text(&query),
                            tag,
                            types,
                            site,
                            min_size,
                            max_size,
                            since,
                            states,
                            duplicates,
                        };
                        remote::history(&mut rpc, &filters, csv).await
                    }
                },
                Command::Archive {
                    target,
                    file,
                    all,
                    json,
                } => remote::archive(&mut rpc, &target, file, all, json).await,
                Command::Extract { list: true, .. } => remote::extract_list(&mut rpc).await,
                Command::Extract {
                    cancel: Some(id), ..
                } => remote::extract_cancel(&mut rpc, &id).await,
                Command::Extract {
                    target: Some(target),
                    file,
                    history,
                    yes,
                    password_stdin,
                    no_password,
                    trash,
                    ..
                } => {
                    let password = remote::PasswordMode::from_flags(password_stdin, no_password);
                    remote::extract(&mut rpc, &target, file, history, yes, password, trash).await
                }
                Command::Stats { query, json } => {
                    remote::stats(&mut rpc, search_text(&query), json).await
                }
                Command::Diagnostic { save } => remote::diagnostic(&mut rpc, save.as_deref()).await,
                Command::Rules { action } => match action.unwrap_or(RulesAction::Show) {
                    RulesAction::Show => remote::rules_show(&mut rpc).await,
                    RulesAction::Add(rule) => {
                        let RuleArgs {
                            name,
                            types,
                            domains,
                            url_regex,
                            name_regex,
                            folder,
                            rename,
                            exec,
                            args,
                            timeout,
                            extract,
                            trash_archive,
                            after_days,
                            archive_to,
                            then_trash,
                            at,
                            disabled,
                        } = *rule;
                        let (categories, extensions): (Vec<String>, Vec<String>) = types
                            .into_iter()
                            .partition(|t| remote::RULE_CATEGORIES.contains(&t.as_str()));
                        let command = exec.map(|program| {
                            let mut c = json!({"program": program, "args": args});
                            if let Some(t) = timeout {
                                c["timeoutS"] = json!(t);
                            }
                            c
                        });
                        let rule = json!({
                            "name": name,
                            "enabled": !disabled,
                            "match": {
                                "categories": categories,
                                "extensions": extensions,
                                "domains": domains,
                                "urlRegex": url_regex,
                                "nameRegex": name_regex,
                            },
                            "actions": {
                                "folder": folder,
                                "rename": rename,
                                "command": command,
                                "extract": extract.then(|| json!({"trash": trash_archive})),
                                "age": after_days.map(|days| if then_trash {
                                    json!({"days": days, "action": "trash"})
                                } else {
                                    json!({"days": days, "action": "move", "folder": archive_to})
                                }),
                            },
                        });
                        remote::rules_add(&mut rpc, rule, at).await
                    }
                    RulesAction::Remove { rule } => {
                        remote::rules_edit(&mut rpc, &rule, remote::RuleEdit::Remove).await
                    }
                    RulesAction::Enable { rule } => {
                        remote::rules_edit(&mut rpc, &rule, remote::RuleEdit::Enable(true)).await
                    }
                    RulesAction::Disable { rule } => {
                        remote::rules_edit(&mut rpc, &rule, remote::RuleEdit::Enable(false)).await
                    }
                    RulesAction::Move { rule, rank } => {
                        remote::rules_edit(&mut rpc, &rule, remote::RuleEdit::MoveTo(rank)).await
                    }
                },
                Command::Tidy { action } => {
                    match action.unwrap_or(TidyAction::Show { json: false }) {
                        TidyAction::Show { json } => remote::tidy_show(&mut rpc, json).await,
                        TidyAction::Keep { id } => remote::tidy_keep(&mut rpc, &id).await,
                    }
                }
                Command::Scan { action } => match action.unwrap_or(ScanAction::Show) {
                    ScanAction::Show => remote::scan_show(&mut rpc).await,
                    ScanAction::Use {
                        antivirus,
                        exec,
                        args,
                        timeout,
                    } => {
                        let mut params = if antivirus == "none" {
                            json!({"antivirus": null, "enabled": false})
                        } else {
                            json!({"antivirus": antivirus})
                        };
                        if antivirus == "custom" {
                            params["program"] = json!(exec);
                            params["args"] = json!(args);
                        } else if exec.is_some() {
                            bail!("--exec : seulement avec custom");
                        }
                        if let Some(t) = timeout {
                            params["timeoutSeconds"] = json!(t);
                        }
                        remote::scan_set(&mut rpc, params).await
                    }
                    ScanAction::On => remote::scan_set(&mut rpc, json!({"enabled": true})).await,
                    ScanAction::Off => remote::scan_set(&mut rpc, json!({"enabled": false})).await,
                    ScanAction::Run { id, history } => {
                        remote::scan_run(&mut rpc, &id, history).await
                    }
                    ScanAction::Test => remote::scan_test(&mut rpc).await,
                    ScanAction::Key { key_stdin, clear } => {
                        let key = if clear {
                            None
                        } else if key_stdin {
                            Some(display::read_line_stdin()?)
                        } else {
                            Some(
                                rpassword::prompt_password("Clé VirusTotal : ")
                                    .context("lecture de la clé")?,
                            )
                        };
                        remote::scan_set(&mut rpc, json!({"virustotalKey": key})).await
                    }
                    ScanAction::Virustotal { id, history } => {
                        remote::scan_virustotal(&mut rpc, &id, history).await
                    }
                },
                Command::Proxy { action } => match action.unwrap_or(ProxyAction::Show) {
                    ProxyAction::Show => remote::proxy_show(&mut rpc).await,
                    ProxyAction::System => {
                        remote::proxy_set(&mut rpc, json!({"mode": "system"})).await
                    }
                    ProxyAction::None => remote::proxy_set(&mut rpc, json!({"mode": "none"})).await,
                    ProxyAction::Manual {
                        url,
                        except,
                        user,
                        password_stdin,
                        keep_password,
                    } => {
                        let mut params =
                            json!({"mode": "manual", "url": url, "exceptions": except});
                        if let Some(user) = user {
                            params["username"] = json!(user);
                            if !keep_password {
                                params["password"] = json!(match password_stdin {
                                    true => display::read_line_stdin()?,
                                    false => rpassword::prompt_password("Mot de passe du proxy : ")
                                        .context("lecture du mot de passe")?,
                                });
                            }
                        }
                        remote::proxy_set(&mut rpc, params).await
                    }
                },
                Command::Dir { path, reset } => {
                    remote::download_dir(&mut rpc, path.as_deref(), reset).await
                }
                Command::Project { action } => match action {
                    ProjectAction::List => remote::projects(&mut rpc).await,
                    ProjectAction::Add(args) => {
                        let ProjectArgs {
                            page,
                            name,
                            dir,
                            copy,
                            tree,
                            depth,
                            max_pages,
                            exclude,
                            same_folder,
                            ignore_robots,
                            max_volume,
                            extensions,
                            regex,
                            min_size,
                            max_size,
                            queue,
                            at,
                            days,
                            every,
                            new_only,
                            feed,
                            first,
                            video,
                            quality,
                            subs,
                            title,
                            replace,
                        } = *args;
                        let opts = remote::ProjectOptions {
                            name: &name,
                            page: &page,
                            dir: dir.as_deref(),
                            copy,
                            tree,
                            crawl: links::Crawl {
                                depth,
                                max_pages,
                                exclude: exclude.unwrap_or_else(|| {
                                    auro_engine::linkscan::crawl::DEFAULT_EXCLUDE.to_owned()
                                }),
                                same_folder,
                                ignore_robots,
                                tree: false,
                            },
                            max_volume,
                            extensions: links::extensions(&extensions),
                            regex,
                            min_size,
                            max_size,
                            queue: queue.as_deref(),
                            at: at.as_deref(),
                            days: days.map(|d| d.0).unwrap_or_default(),
                            every,
                            new_only,
                            feed,
                            first,
                            video: video.then(|| remote::FeedVideoOptions {
                                quality: quality.unwrap_or_else(|| "best".into()),
                                subtitles: subs,
                                title,
                            }),
                            replace,
                        };
                        remote::project_add(&mut rpc, &opts).await
                    }
                    ProjectAction::Run { project, .. } => {
                        if let Some(task) = remote::project_run(&mut rpc, &project, false).await? {
                            println!("Tâche {task} ; pour la suivre : auro watch");
                        }
                        Ok(())
                    }
                    ProjectAction::Remove { project } => {
                        remote::project_remove(&mut rpc, &project).await
                    }
                    ProjectAction::Pause { project } => {
                        remote::project_pause(&mut rpc, &project, true).await
                    }
                    ProjectAction::Resume { project } => {
                        remote::project_pause(&mut rpc, &project, false).await
                    }
                },
                Command::Settings { action } => match action {
                    SettingsAction::Export { output, only } => {
                        remote::settings_export(&mut rpc, output.as_deref(), &only).await
                    }
                    SettingsAction::Import { file, only, yes } => {
                        remote::settings_import(&mut rpc, &file, &only, yes).await
                    }
                },
                Command::Login { action } => match action {
                    LoginAction::List => remote::logins(&mut rpc).await,
                    LoginAction::Set {
                        site,
                        username,
                        password_stdin,
                        keep_password,
                        allow_plain,
                        require_tls,
                        key,
                        no_key,
                    } => {
                        let password = match (keep_password, password_stdin) {
                            (true, _) => None,
                            (false, true) => Some(display::read_line_stdin()?),
                            (false, false) => Some(
                                rpassword::prompt_password(if key.is_some() {
                                    "Phrase de passe de la clé (vide si elle n'en a pas) : "
                                } else {
                                    "Mot de passe : "
                                })
                                .context("lecture du mot de passe")?,
                            ),
                        };
                        let plain = match (allow_plain, require_tls) {
                            (true, _) => Some(true),
                            (_, true) => Some(false),
                            _ => None,
                        };
                        let key_path = match (key, no_key) {
                            (Some(path), _) => Some(
                                std::path::absolute(&path)?
                                    .to_str()
                                    .context("chemin de la clé hors UTF-8")?
                                    .to_owned(),
                            ),
                            (None, true) => Some(String::new()),
                            (None, false) => None,
                        };
                        let change = remote::LoginChange {
                            password,
                            allow_plain: plain,
                            key_path,
                        };
                        remote::login_set(&mut rpc, &site, &username, change).await
                    }
                    LoginAction::Remove { site } => remote::login_remove(&mut rpc, &site).await,
                },
                Command::Notify { action } => match action.unwrap_or(NotifyAction::List) {
                    NotifyAction::List => remote::notify_targets(&mut rpc).await,
                    NotifyAction::Add {
                        kind,
                        url,
                        name,
                        options,
                    } => {
                        let mut params = notify_params(&options)?;
                        params["kind"] = json!(kind);
                        params["url"] = json!(url);
                        params["name"] = json!(name);
                        remote::notify_set(&mut rpc, None, params).await
                    }
                    NotifyAction::Edit {
                        target,
                        url,
                        rename,
                        no_token,
                        named,
                        enable,
                        options,
                    } => {
                        let mut params = notify_params(&options)?;
                        if let Some(url) = url {
                            params["url"] = json!(url);
                        }
                        if let Some(name) = rename {
                            params["name"] = json!(name);
                        }
                        if no_token {
                            params["token"] = serde_json::Value::Null;
                        }
                        if named {
                            params["discreet"] = json!(false);
                        }
                        if enable {
                            params["enabled"] = json!(true);
                        }
                        remote::notify_set(&mut rpc, Some(&target), params).await
                    }
                    NotifyAction::Remove { target } => {
                        remote::notify_remove(&mut rpc, &target).await
                    }
                    NotifyAction::Test { target } => remote::notify_test(&mut rpc, &target).await,
                },
                Command::Hostkey { action } => match action.unwrap_or(HostkeyAction::List) {
                    HostkeyAction::List => remote::host_keys(&mut rpc).await,
                    HostkeyAction::Accept {
                        server,
                        fingerprint,
                    } => remote::host_key_accept(&mut rpc, &server, &fingerprint).await,
                    HostkeyAction::Remove { server } => {
                        remote::host_key_remove(&mut rpc, &server).await
                    }
                },
                Command::Remote { action } => match action.unwrap_or(RemoteAction::Status) {
                    RemoteAction::Status => remote::remote_status(&mut rpc).await,
                    RemoteAction::Enable { listen } => {
                        let change = remote::RemoteChange {
                            enabled: Some(true),
                            listen: listen.as_deref(),
                            ..Default::default()
                        };
                        remote::remote_set(&mut rpc, change).await
                    }
                    RemoteAction::Disable => {
                        let change = remote::RemoteChange {
                            enabled: Some(false),
                            ..Default::default()
                        };
                        remote::remote_set(&mut rpc, change).await
                    }
                    RemoteAction::AllowPrivate { value } => {
                        let change = remote::RemoteChange {
                            allow_private: Some(value == "on"),
                            ..Default::default()
                        };
                        remote::remote_set(&mut rpc, change).await
                    }
                    RemoteAction::Hosts { names, clear } => {
                        let change = remote::RemoteChange {
                            hosts: Some(if clear { Vec::new() } else { names }),
                            ..Default::default()
                        };
                        remote::remote_set(&mut rpc, change).await
                    }
                    RemoteAction::Cert { file, key, .. } => {
                        let change = remote::RemoteChange {
                            tls_files: Some(file.zip(key)),
                            ..Default::default()
                        };
                        remote::remote_set(&mut rpc, change).await
                    }
                },
                Command::Plugin { action } => match action {
                    PluginAction::Install { file, yes } => {
                        remote::plugin_install(&mut rpc, &file, yes).await
                    }
                    PluginAction::List => remote::plugins(&mut rpc).await,
                    PluginAction::Remove { plugin } => {
                        remote::plugin_remove(&mut rpc, &plugin).await
                    }
                    PluginAction::Enable { plugin } => {
                        remote::plugin_enable(&mut rpc, &plugin, true).await
                    }
                    PluginAction::Disable { plugin } => {
                        remote::plugin_enable(&mut rpc, &plugin, false).await
                    }
                    PluginAction::Resolve { page } => remote::plugin_resolve(&mut rpc, &page).await,
                    PluginAction::Add {
                        page,
                        dir,
                        select,
                        paused,
                        force,
                    } => {
                        let select = select.as_ref().map(|s| s.0.as_slice());
                        remote::plugin_add(&mut rpc, &page, select, &dir, paused, force).await
                    }
                },
                Command::Token { action } => match action {
                    TokenAction::Create { name, scope } => {
                        remote::token_create(&mut rpc, &name, &scope).await
                    }
                    TokenAction::List => remote::tokens(&mut rpc).await,
                    TokenAction::Revoke { token } => remote::token_revoke(&mut rpc, &token).await,
                },
                Command::Schedule { action } => match action {
                    ScheduleAction::List => remote::schedules(&mut rpc).await,
                    ScheduleAction::Set {
                        days,
                        from,
                        to,
                        queue,
                        then,
                    } => {
                        let spec = remote::WindowSpec {
                            days: &days.0,
                            from: &from,
                            to: &to,
                            then: &then,
                        };
                        remote::schedule_set(&mut rpc, queue.as_deref(), &spec).await
                    }
                    ScheduleAction::Clear { queue } => {
                        remote::schedule_clear(&mut rpc, queue.as_deref()).await
                    }
                    ScheduleAction::Cancel => remote::cancel_end_action(&mut rpc).await,
                },
                Command::Queue { action } => match action {
                    QueueAction::List => remote::queues(&mut rpc).await,
                    QueueAction::Create {
                        name,
                        max_active,
                        limit,
                    } => {
                        let limit = limit.and_then(|l| l.0);
                        remote::queue_create(&mut rpc, &name, max_active, limit).await
                    }
                    QueueAction::Update {
                        queue,
                        name,
                        max_active,
                        limit,
                    } => {
                        let change = remote::QueueEdit {
                            name: name.as_deref(),
                            max_active,
                            limit,
                        };
                        remote::queue_update(&mut rpc, &queue, &change).await
                    }
                },
                _ => unreachable!("commandes sans moteur traitées dans main"),
            }
        }
    }
}

async fn engine(action: EngineAction, target: &Target) -> Result<()> {
    let endpoint = &target.endpoint;
    match action {
        EngineAction::Start { db } => {
            if Rpc::connect(endpoint).await.is_ok() {
                println!("Le moteur tourne déjà sur {endpoint}.");
                return Ok(());
            }
            client::check_start(endpoint, db.as_deref())?;
            client::start_daemon(endpoint, db.as_deref(), target.ca_cert.as_deref())?;
            client::wait_for(endpoint).await?;
            println!("Moteur démarré sur {endpoint}.");
            Ok(())
        }
        EngineAction::Status => match Rpc::connect(endpoint).await {
            Ok(mut rpc) => remote::status(&mut rpc, endpoint).await,
            Err(_) => {
                println!("Aucun moteur sur {endpoint}.");
                Ok(())
            }
        },
        EngineAction::Stop => {
            let Ok(mut rpc) = Rpc::connect(endpoint).await else {
                println!("Aucun moteur sur {endpoint}.");
                return Ok(());
            };
            rpc.call("engine.shutdown", json!({"graceful": true}))
                .await?;
            // Le moteur ferme la connexion quand il a tout enregistré.
            let _ = rpc.notification().await;
            println!("Moteur arrêté.");
            Ok(())
        }
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

fn http_client(ca: Option<&Path>) -> Result<Client> {
    Ok(match ca {
        None => Client::new()?,
        Some(path) => {
            let pem = std::fs::read(path)
                .with_context(|| format!("impossible de lire {}", path.display()))?;
            Client::with_extra_roots(&pem)?
        }
    })
}

fn probe(url: &str, ca: Option<&Path>) -> Result<()> {
    let runtime = runtime()?;
    let client = http_client(ca)?;
    let probe = match runtime.block_on(client.probe(url, &[])) {
        Ok(probe) => probe,
        Err(error) => {
            let code = error.error_code().unwrap_or("demande invalide");
            let retry = if error.retryable() {
                "nouvelle tentative possible"
            } else {
                "échec définitif"
            };
            bail!("{error} [{code}, {retry}]");
        }
    };

    // Sans la requête : elle peut porter un jeton (SPEC §8.2).
    let mut shown = probe.final_url.clone();
    shown.set_query(None);
    println!("Adresse finale  : {shown}");
    println!("Nom du fichier  : {}", probe.file_name);
    match probe.total_bytes {
        Some(total) => println!("Taille          : {total} octets"),
        None => println!("Taille          : inconnue"),
    }
    if probe.accepts_ranges {
        println!("Plages          : acceptées (segmentation et reprise possibles)");
    } else {
        println!("Plages          : refusées (un seul flux, reprise impossible)");
    }
    println!(
        "ETag            : {}",
        probe.etag.as_deref().unwrap_or("absent")
    );
    println!(
        "Last-Modified   : {}",
        probe.last_modified.as_deref().unwrap_or("absent")
    );
    if probe.downgraded {
        println!("Attention       : une redirection est passée de HTTPS à HTTP");
    }
    Ok(())
}

#[cfg(test)]
#[path = "man_pages.rs"]
mod man_pages;

#[cfg(test)]
mod tests {
    use super::*;

    /// Seule l'écriture sur une sortie fermée s'arrête sans message.
    #[test]
    fn only_a_closed_output_is_quiet() {
        let code = if cfg!(windows) { 232 } else { 32 };
        assert!(closed_output(&format!(
            "failed printing to stdout: Broken pipe (os error {code})"
        )));
        if cfg!(windows) {
            assert!(closed_output(
                "failed printing to stdout: Le canal de communication a été fermé. (os error 109)"
            ));
        }
        // Disque plein derrière `>`, autre flux, autre panique : le message reste.
        assert!(!closed_output(
            "failed printing to stdout: No space left on device (os error 28)"
        ));
        assert!(!closed_output(&format!(
            "failed printing to stderr: Broken pipe (os error {code})"
        )));
        assert!(!closed_output("index out of bounds (os error 32)"));
    }

    /// `auro project add --feed --video` (abonnements vidéo, SPEC §7.23) : qualité, langues,
    /// filtre du titre ; les options de vidéo demandent `--video`, qui exclut les filtres de
    /// fichiers et demande `--feed`.
    #[test]
    fn notify_events_and_options_are_read_from_the_command_line() {
        assert_eq!(
            notify_events(&["disk".into(), "done".into(), "failed".into(), "done".into()]),
            Ok(vec!["completed", "failed", "diskFull"])
        );
        assert_eq!(notify_events(&["all".into()]).unwrap().len(), 7);
        assert_eq!(
            notify_events(&["suspect".into(), "done".into()]),
            Ok(vec!["completed", "suspect"])
        );
        assert_eq!(notify_events(&["none".into()]), Ok(vec![]));
        assert!(notify_events(&["started".into()]).is_err());
        let cli = Cli::try_parse_from([
            "auro",
            "notify",
            "add",
            "ntfy",
            "https://ntfy.sh/sujet",
            "--name",
            "Téléphone",
            "--events",
            "failed,new",
            "--discreet",
            "--lang",
            "en",
        ])
        .unwrap();
        let Command::Notify {
            action: Some(NotifyAction::Add { kind, options, .. }),
        } = cli.command
        else {
            panic!("notify add attendu");
        };
        assert_eq!(kind, "ntfy");
        let params = notify_params(&options).unwrap();
        assert_eq!(
            params,
            json!({"events": ["failed", "newItems"], "discreet": true, "language": "en"})
        );
        // Jamais le jeton en argument ; jamais deux façons de le donner.
        assert!(
            Cli::try_parse_from([
                "auro",
                "notify",
                "add",
                "webhook",
                "https://h.org",
                "--name",
                "h",
                "--token",
                "abc"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from(["auro", "notify", "edit", "h", "--token", "--no-token"]).is_err()
        );
        assert!(
            Cli::try_parse_from([
                "auro",
                "notify",
                "add",
                "discord",
                "https://h.org",
                "--name",
                "h"
            ])
            .is_err()
        );
        let cli = Cli::try_parse_from(["auro", "notify"]).unwrap();
        assert!(matches!(cli.command, Command::Notify { action: None }));
    }

    #[test]
    fn a_video_feed_is_read_from_the_command_line() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(
                [
                    "auro",
                    "project",
                    "add",
                    "https://exemple.org/c/chaine",
                    "--name",
                    "C",
                ]
                .iter()
                .chain(args)
                .copied(),
            )
        };
        let cli = parse(&[
            "--feed",
            "--video",
            "--quality",
            "720",
            "--subs",
            "fr,en",
            "--title",
            "épisode",
        ])
        .unwrap();
        let Command::Project {
            action: ProjectAction::Add(args),
        } = cli.command
        else {
            panic!("pas project add");
        };
        assert!(args.video);
        assert_eq!(args.quality.as_deref(), Some("720"));
        assert_eq!(args.subs, ["fr", "en"]);
        assert_eq!(args.title.as_deref(), Some("épisode"));
        for refused in [
            &["--video"][..],
            &["--feed", "--quality", "720"],
            &["--feed", "--video", "--quality", "360"],
            &["--feed", "--video", "-e", "mp4"],
            &["--feed", "--video", "--regex", "x"],
        ] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }

    /// `auro history` : mots et options mêlés, joints en un texte à syntaxe (SPEC §7.23).
    #[test]
    fn history_words_make_one_search_text() {
        let words = |args: &[&str]| {
            let cli = Cli::try_parse_from(["auro", "history"].iter().chain(args).copied()).unwrap();
            match cli.command {
                Command::History {
                    query, tag, csv, ..
                } => (search_text(&query), tag, csv),
                _ => panic!("pas history"),
            }
        };
        assert_eq!(words(&[]), (None, None, false));
        assert_eq!(words(&[" "]).0, None);
        assert_eq!(
            words(&[
                "site:a.org",
                ">4G",
                "--tag",
                "linux",
                "rapport -brouillon",
                "--csv"
            ]),
            (
                Some("site:a.org >4G rapport -brouillon".into()),
                Some("linux".into()),
                true
            )
        );
        assert_eq!(
            words(&["--", "-brouillon", "\"mot à mot\""]).0.as_deref(),
            Some("-brouillon \"mot à mot\"")
        );
    }

    /// Pages de manuel d'`auro` (étape 9a), et leur installation par le paquet `.deb` :
    /// `bundle.linux.deb.files` de `apps/desktop/tauri.bundle.json` donne toutes les pages de
    /// `docs/man` (celles d'`aurod` comprises), sous `/usr/share/man/man1`. Ses autres
    /// fichiers (le service systemd de l'utilisateur, étape 8.6b) restent tels quels.
    #[test]
    fn man_pages_are_up_to_date() {
        use clap::CommandFactory;
        man_pages::check("auro", Cli::command());

        let path = man_pages::dir().join("../../apps/desktop/tauri.bundle.json");
        let mut bundle: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut pages = man_pages::existing("auro");
        pages.extend(man_pages::existing("aurod"));
        let wanted: serde_json::Map<String, serde_json::Value> = pages
            .iter()
            .map(|name| {
                (
                    format!("/usr/share/man/man1/{name}"),
                    serde_json::Value::String(format!("../../docs/man/{name}")),
                )
            })
            .collect();
        const MAN: &str = "/usr/share/man/man1/";
        let files = bundle["bundle"]["linux"]["deb"]["files"]
            .as_object_mut()
            .expect("bundle.linux.deb.files");
        if std::env::var_os("AURO_UPDATE_MAN").is_some() {
            files.retain(|key, _| !key.starts_with(MAN));
            files.extend(wanted);
            let text = serde_json::to_string_pretty(&bundle).unwrap() + "\n";
            std::fs::write(&path, text).unwrap();
            return;
        }
        let installed: serde_json::Map<String, serde_json::Value> = files
            .iter()
            .filter(|(key, _)| key.starts_with(MAN))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        assert_eq!(
            installed, wanted,
            "pages du paquet .deb (tauri.bundle.json) pas à jour : AURO_UPDATE_MAN=1 cargo test -p auro-cli man_pages"
        );
    }

    #[test]
    fn intervals_are_read_in_minutes_hours_or_days() {
        assert_eq!(parse_every("15m"), Ok(15));
        assert_eq!(parse_every("2h"), Ok(120));
        assert_eq!(parse_every("1h30"), Ok(90));
        assert_eq!(parse_every("1H30M"), Ok(90));
        assert_eq!(parse_every("7j"), Ok(10_080));
        assert_eq!(parse_every("1d"), Ok(1_440));
        for bad in ["14m", "8j", "90", "h", "2x", "", "1h-30"] {
            assert!(parse_every(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn days_are_read_as_lists_ranges_or_all() {
        assert_eq!(parse_days("1-5").unwrap().0, [1, 2, 3, 4, 5]);
        assert_eq!(parse_days("7,6,6").unwrap().0, [6, 7]);
        assert_eq!(parse_days("1,3-4").unwrap().0, [1, 3, 4]);
        assert_eq!(parse_days("tous").unwrap().0, [1, 2, 3, 4, 5, 6, 7]);
        for bad in ["0", "8", "5-1", "lun", ""] {
            assert!(parse_days(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn file_ranks_are_read_as_lists_and_ranges() {
        assert_eq!(parse_selection("0").unwrap().0, [0]);
        assert_eq!(parse_selection("4,0,2-3,3").unwrap().0, [0, 2, 3, 4]);
        for bad in ["3-1", "a", "", "-1", "0-200000"] {
            assert!(parse_selection(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn setting_values_are_typed() {
        use serde_json::{Value, json};
        assert_eq!(remote::setting_value("oui"), json!(true));
        assert_eq!(remote::setting_value("OFF"), json!(false));
        assert_eq!(remote::setting_value("none"), Value::Null);
        assert_eq!(remote::setting_value("2"), json!(2));
        assert_eq!(remote::setting_value("1.5"), json!(1.5));
        assert_eq!(remote::setting_value("Ethernet 2"), json!("Ethernet 2"));
        assert_eq!(remote::setting_value("inf"), json!("inf"));
    }
}
