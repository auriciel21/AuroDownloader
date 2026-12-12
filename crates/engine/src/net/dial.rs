//! Connexions TCP que le moteur ouvre lui-même (FTP, SFTP : F-08, SPEC §7.22) : en direct
//! ou par un proxy SOCKS5 manuel, et réseau public seulement pour les tâches à jeton
//! (SPEC §7.19). Les connexions HTTP passent par reqwest ([`super::proxy::apply`]).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use percent_encoding::percent_decode_str;
use reqwest::Url;
use tokio::net::TcpStream;

use super::socks::{self, Target as SocksTarget};
use super::{NetError, proxy, reach};

/// Ce que le client donne aux modules FTP et SFTP : délais, proxy, réseau public, et
/// réglages partagés par ses copies (`S`, propres au protocole ; audit F12).
pub(crate) struct Context<'a, S> {
    pub connect: Duration,
    pub read: Duration,
    pub proxy: proxy::Effective,
    pub public_only: bool,
    pub shared: &'a Arc<S>,
}

/// `future`, au plus pendant `limit` (audit F12).
pub(crate) async fn within<T>(
    limit: Duration,
    future: impl Future<Output = Result<T, NetError>>,
) -> Result<T, NetError> {
    tokio::time::timeout(limit, future)
        .await
        .map_err(|_| NetError::ReadTimeout(limit))?
}

/// IPv4 d'abord, IPv6 ensuite, chaque famille dans l'ordre du résolveur (SPEC §7.1,
/// décision de l'utilisateur du 2026-12-09) : la route IPv6 d'un fournisseur peut porter de
/// plus petits paquets que l'IPv4, d'où 7 % d'octets en plus pour le même fichier (relevé
/// de `docs/MESURES.md` du même jour). Une adresse IPv6 seule reste joignable : FTP et SFTP
/// essaient chaque adresse à son tour ([`connect_any`]), reqwest passe à l'autre famille
/// après 300 ms (« Happy Eyeballs » de hyper-util, famille de la première adresse d'abord).
pub(crate) fn ipv4_first(addrs: &mut [SocketAddr]) {
    // Tri stable : l'ordre du résolveur est gardé dans chaque famille.
    addrs.sort_by_key(SocketAddr::is_ipv6);
}

/// Un hôte sans les crochets d'une adresse IPv6 (audit F15).
pub(crate) fn bare(host: &str) -> &str {
    host.trim_start_matches('[').trim_end_matches(']')
}

/// Hôte d'une adresse FTP ou SFTP, sans crochets et en minuscules ; `protocol` nomme le
/// protocole dans l'erreur (audit F15).
pub(crate) fn server_host(url: &Url, protocol: &str) -> Result<String, NetError> {
    url.host_str()
        .map(bare)
        .filter(|h| !h.is_empty())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| NetError::InvalidUrl(format!("adresse {protocol} sans hôte")))
}

/// Préparation d'un fichier FTP ou SFTP (audit F16) : l'adresse sans ses identifiants, le
/// nom tiré du chemin, aucun validateur sinon la date ; les plages seulement avec une taille
/// connue et `ranges` (FTP : `REST` accepté).
pub(crate) fn file_probe(
    url: &Url,
    path: &str,
    total: Option<u64>,
    modified: Option<String>,
    ranges: bool,
) -> super::Probe {
    let mut final_url = url.clone();
    let _ = final_url.set_username("");
    let _ = final_url.set_password(None);
    let name = path.rsplit('/').next().unwrap_or_default();
    super::Probe {
        final_url,
        total_bytes: total,
        accepts_ranges: total.is_some() && ranges,
        etag: None,
        last_modified: modified,
        file_name: super::filename::sanitize(name, super::filename::NameRules::native()),
        downgraded: false,
        content_type: None,
        attachment: false,
    }
}

/// Nom ou mot de passe écrit dans une adresse, décodé (audit F14).
pub(crate) fn decode_userinfo(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

/// Chemin réseau des connexions vers un serveur.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Route {
    Direct {
        /// Réseau public seulement : adresses résolues et vérifiées ici.
        public_only: bool,
    },
    Socks {
        proxy: String,
        login: Option<(String, String)>,
        /// Résolution locale (`socks5://`) ; sinon le proxy résout (`socks5h://`).
        local: bool,
        public_only: bool,
    },
}

impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Route::Direct { public_only } => write!(f, "direct:{public_only}"),
            Route::Socks {
                proxy,
                login,
                local,
                public_only,
            } => write!(
                f,
                "socks:{proxy}:{}:{local}:{public_only}",
                login.as_ref().map_or("", |(u, _)| u.as_str())
            ),
        }
    }
}

/// L'hôte est-il une exception du proxy manuel (joint en direct) ? `*`, un nom (et ses
/// sous-domaines), `.domaine`, une adresse ou un réseau `adresse/longueur`.
pub(crate) fn excepted(host: &str, exceptions: &[String]) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let ip: Option<IpAddr> = host.parse().ok();
    exceptions.iter().any(|e| {
        let e = e.trim().trim_end_matches('.').to_ascii_lowercase();
        if e == "*" {
            return true;
        }
        if let Some((net, bits)) = e.split_once('/') {
            let (Ok(net), Ok(bits), Some(ip)) = (net.parse::<IpAddr>(), bits.parse::<u32>(), ip)
            else {
                return false;
            };
            return in_network(ip, net, bits);
        }
        let bare = e.trim_start_matches('.');
        host == bare || host.ends_with(&format!(".{bare}"))
    })
}

pub(crate) fn in_network(ip: IpAddr, net: IpAddr, bits: u32) -> bool {
    match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(n)) if bits <= 32 => {
            let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
            u32::from(a) & mask == u32::from(n) & mask
        }
        (IpAddr::V6(a), IpAddr::V6(n)) if bits <= 128 => {
            let mask = u128::MAX.checked_shl(128 - bits).unwrap_or(0);
            u128::from(a) & mask == u128::from(n) & mask
        }
        _ => false,
    }
}

/// Le chemin des connexions FTP et SFTP vers `host` : SOCKS5 du proxy manuel, sinon en direct
/// (proxy HTTP ou du système : décision de l'utilisateur du 2026-11-17).
pub(crate) fn route_for(effective: &proxy::Effective, public_only: bool, host: &str) -> Route {
    let direct = Route::Direct { public_only };
    if proxy::route(effective, public_only) != proxy::Route::Manual {
        return direct;
    }
    let Some(url) = effective
        .settings
        .url
        .as_deref()
        .and_then(|u| Url::parse(u).ok())
    else {
        return direct;
    };
    if !matches!(url.scheme(), "socks5" | "socks5h")
        || excepted(host, &effective.settings.exceptions)
    {
        return direct;
    }
    let (Some(proxy_host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return direct;
    };
    Route::Socks {
        proxy: format!("{}:{port}", bare(proxy_host)),
        login: effective
            .settings
            .username
            .clone()
            .map(|u| (u, effective.password.clone().unwrap_or_default())),
        local: public_only || url.scheme() == "socks5",
        public_only,
    }
}

pub(crate) fn net_error(error: std::io::Error, connect: bool) -> NetError {
    if error.kind() == std::io::ErrorKind::TimedOut {
        return NetError::Socket {
            connect,
            text: "délai dépassé".into(),
        };
    }
    NetError::Socket {
        connect,
        text: error.to_string(),
    }
}

/// Adresses de `host` ; avec `public_only`, celles du réseau public seulement.
pub(crate) async fn resolve(
    host: &str,
    port: u16,
    public_only: bool,
) -> Result<Vec<SocketAddr>, NetError> {
    let mut found: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((host, port))
            .await
            .map_err(|e| net_error(e, true))?
            .collect(),
    };
    ipv4_first(&mut found);
    if public_only {
        let name = host.trim_end_matches('.').to_ascii_lowercase();
        if name == "localhost" || name.ends_with(".localhost") {
            return Err(NetError::AddressForbidden);
        }
        let public: Vec<_> = found
            .into_iter()
            .filter(|a| reach::is_public(a.ip()))
            .collect();
        if public.is_empty() {
            return Err(NetError::AddressForbidden);
        }
        return Ok(public);
    }
    if found.is_empty() {
        return Err(NetError::BadResponse("nom d'hôte introuvable"));
    }
    Ok(found)
}

pub(crate) async fn connect_any(addrs: &[SocketAddr]) -> Result<TcpStream, NetError> {
    let mut last = None;
    for addr in addrs {
        match TcpStream::connect(addr).await {
            Ok(stream) => return Ok(stream),
            Err(e) => last = Some(e),
        }
    }
    Err(net_error(
        last.unwrap_or_else(|| std::io::Error::other("aucune adresse")),
        true,
    ))
}

/// Délai d'ouverture d'une connexion, poignée de main SOCKS5 comprise : un proxy ou un
/// serveur muet ne garde ni socket ni tâche (audit F5).
const DIAL_TIMEOUT: Duration = Duration::from_secs(30);

/// Ouvre une connexion TCP vers `host:port` par `route`. `peer` : adresse déjà joignable
/// (connexion de données en direct, celle de la connexion de commande).
pub(crate) async fn dial(
    route: &Route,
    host: &str,
    port: u16,
    peer: Option<SocketAddr>,
) -> Result<TcpStream, NetError> {
    tokio::time::timeout(DIAL_TIMEOUT, dial_now(route, host, port, peer))
        .await
        .unwrap_or_else(|_| {
            Err(NetError::Socket {
                connect: true,
                text: "délai dépassé".into(),
            })
        })
}

async fn dial_now(
    route: &Route,
    host: &str,
    port: u16,
    peer: Option<SocketAddr>,
) -> Result<TcpStream, NetError> {
    match route {
        Route::Direct { public_only } => match peer {
            Some(addr) => {
                if *public_only && !reach::is_public(addr.ip()) {
                    return Err(NetError::AddressForbidden);
                }
                connect_any(&[addr]).await
            }
            None => connect_any(&resolve(host, port, *public_only).await?).await,
        },
        Route::Socks {
            proxy,
            login,
            local,
            public_only,
        } => {
            // Résolution locale : chaque adresse à son tour, comme en direct (audit F7).
            let targets: Vec<SocksTarget> = if *local {
                resolve(host, port, *public_only)
                    .await?
                    .into_iter()
                    .map(SocksTarget::Addr)
                    .collect()
            } else {
                vec![SocksTarget::Name(host.to_owned(), port)]
            };
            let login = login.as_ref().map(|(u, p)| (u.as_str(), p.as_str()));
            let mut last = None;
            for target in &targets {
                // Proxy injoignable : passager, la tâche réessaie (audit F3).
                let stream =
                    TcpStream::connect(proxy.as_str())
                        .await
                        .map_err(|e| NetError::Socket {
                            connect: true,
                            text: format!("proxy SOCKS5 injoignable : {e}"),
                        })?;
                match socks::handshake(stream, target, login).await {
                    Ok(stream) => return Ok(stream),
                    Err(e) => match socks_error(e) {
                        // Le proxy lui-même refuse : une autre adresse n'y changera rien.
                        refused @ NetError::Proxy(_) => return Err(refused),
                        other => last = Some(other),
                    },
                }
            }
            Err(last.unwrap_or(NetError::BadResponse("nom d'hôte introuvable")))
        }
    }
}

/// Erreur d'une poignée de main SOCKS5. Le proxy refuse (identifiant, méthode, règles) ou
/// répond n'importe quoi : définitif, les réglages sont à corriger. Le reste (destination
/// injoignable, coupure) est passager (audit F3 : c'était l'inverse).
fn socks_error(error: std::io::Error) -> NetError {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::InvalidData => {
            NetError::Proxy(error.to_string())
        }
        _ => net_error(error, true),
    }
}

/// Réseau public seulement ?
pub(crate) fn route_public(route: &Route) -> bool {
    match route {
        Route::Direct { public_only } | Route::Socks { public_only, .. } => *public_only,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::proxies::socks5_proxy;

    fn socks(proxy: String, login: Option<(&str, &str)>) -> Route {
        Route::Socks {
            proxy,
            login: login.map(|(u, p)| (u.to_owned(), p.to_owned())),
            local: true,
            public_only: false,
        }
    }

    /// Audit F3 : un proxy injoignable est passager (la tâche réessaie), un identifiant
    /// refusé est définitif (c'était l'inverse).
    #[tokio::test]
    async fn proxy_errors_are_classed_by_who_refuses() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let e = dial(&socks(closed.to_string(), None), "127.0.0.1", 9, None)
            .await
            .unwrap_err();
        assert!(e.retryable(), "proxy injoignable : passager ({e:?})");

        let proxy = socks5_proxy(Some(("moi", "secret")));
        let route = socks(proxy.addr.to_string(), Some(("moi", "faux")));
        let e = dial(&route, "127.0.0.1", 9, None).await.unwrap_err();
        assert!(!e.retryable(), "identifiant refusé : définitif ({e:?})");
    }

    /// Aucune adresse IPv4 après une IPv6.
    fn ipv4_first_order(addrs: &[SocketAddr]) -> bool {
        addrs
            .windows(2)
            .all(|w| !(w[0].is_ipv6() && w[1].is_ipv4()))
    }

    #[test]
    fn ipv4_comes_first_and_each_family_keeps_its_order() {
        let at = |s: &str| s.parse::<SocketAddr>().unwrap();
        let mut addrs = vec![
            at("[2001:db8::1]:80"),
            at("192.0.2.1:80"),
            at("[2001:db8::2]:80"),
            at("192.0.2.2:80"),
        ];
        ipv4_first(&mut addrs);
        assert_eq!(
            addrs,
            [
                at("192.0.2.1:80"),
                at("192.0.2.2:80"),
                at("[2001:db8::1]:80"),
                at("[2001:db8::2]:80"),
            ]
        );
    }

    /// FTP et SFTP : un serveur joignable seulement en IPv6 l'est encore, l'adresse IPv4
    /// refusée d'abord (IPv4 tenue refusée : `testing::ipv6_only_listener`).
    #[tokio::test]
    async fn an_ipv6_only_server_is_still_reached() {
        let Some((listener, _refusing)) = crate::testing::ipv6_only_listener() else {
            eprintln!("pas d'IPv6 sur la boucle locale : test sauté");
            return;
        };
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        tokio::spawn(async move { while listener.accept().await.is_ok() {} });
        let addrs = [
            SocketAddr::from(([127, 0, 0, 1], port)),
            SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port)),
        ];
        let stream = connect_any(&addrs).await.unwrap();
        assert!(stream.peer_addr().unwrap().is_ipv6());
    }

    /// Audit F7 : en résolution locale, chaque adresse à son tour. `localhost` donne
    /// souvent `::1` d'abord, où rien n'écoute ici.
    #[tokio::test]
    async fn socks_with_local_resolution_tries_each_address() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { while listener.accept().await.is_ok() {} });
        let proxy = socks5_proxy(None);
        let found = resolve("localhost", port, false).await.unwrap();
        assert!(ipv4_first_order(&found), "{found:?}");
        let stream = dial(
            &socks(proxy.addr.to_string(), None),
            "localhost",
            port,
            None,
        )
        .await;
        assert!(stream.is_ok(), "{found:?} : {:?}", stream.err());
    }
}
