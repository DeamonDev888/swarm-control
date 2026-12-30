//! POST HTTP/1.1 brut, une requête par connexion.

use super::url::Target;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Plafond d'une réponse : au-delà, l'échange est abandonné (même borne que LiteMCP).
const MAX_RESPONSE: usize = 64 * 1024 * 1024;

pub enum PostError {
    /// Connexion impossible : rien n'a été envoyé, l'appelant peut se rabattre sur autre chose.
    Unreachable(String),
    /// Échec après l'envoi : la demande a peut-être été traitée.
    Failed(String),
}

pub fn post(
    target: &Target,
    headers: &[(&str, &str)],
    body: &str,
    wait: Duration,
) -> Result<String, PostError> {
    let deadline = Instant::now() + wait;
    let connect_timeout = wait.min(Duration::from_secs(5));
    let mut addrs = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|e| PostError::Unreachable(e.to_string()))?;
    let Some(first_addr) = addrs.next() else {
        return Err(PostError::Unreachable(format!(
            "adresse introuvable: {}:{}",
            target.host, target.port
        )));
    };
    let mut stream = TcpStream::connect_timeout(&first_addr, connect_timeout);
    if stream.is_err() {
        for addr in addrs {
            if let Ok(s) = TcpStream::connect_timeout(&addr, connect_timeout) {
                stream = Ok(s);
                break;
            }
        }
    }
    let mut stream = stream.map_err(|e| PostError::Unreachable(e.to_string()))?;
    let failed = |e: std::io::Error| PostError::Failed(e.to_string());
    stream.set_read_timeout(Some(wait)).map_err(failed)?;
    stream.set_write_timeout(Some(wait)).map_err(failed)?;

    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nAccept: application/json\r\n",
        target.path, target.host, target.port
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(token) = crate::server::token()
        && stream.peer_addr().is_ok_and(|peer| may_receive_token(peer.ip()))
    {
        head.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));
    stream.write_all(head.as_bytes()).map_err(failed)?;
    stream.write_all(body.as_bytes()).map_err(failed)?;

    let raw = read_all(&mut stream, deadline).map_err(PostError::Failed)?;
    let Some(split_pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err(PostError::Failed("réponse HTTP vide".into()));
    };
    let head_str = String::from_utf8_lossy(&raw[..split_pos]);
    let status_line = head_str.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| PostError::Failed(format!("statut HTTP illisible: {status_line}")))?;
    let payload_bytes = &raw[split_pos + 4..];
    let body_bytes = if head_str.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        dechunk_bytes(payload_bytes)
    } else {
        payload_bytes.to_vec()
    };
    let body_text = String::from_utf8_lossy(&body_bytes).into_owned();
    if !(200..300).contains(&status_code) {
        return Err(PostError::Failed(format!("HTTP {status_code}: {body_text}")));
    }
    Ok(body_text)
}

/// Le jeton partagé part en HTTP clair : jamais au-delà de la machine ou du réseau privé.
/// L'adresse jugée est celle réellement jointe, pas le nom écrit dans l'URL.
fn may_receive_token(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => may_receive_token(IpAddr::V4(v4)),
            None => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
        },
    }
}

/// Lit jusqu'à la fermeture, sous un délai **total** et un plafond de taille : un serveur
/// qui goutte un octet de temps en temps ne retient pas l'appelant.
pub(crate) fn read_all(stream: &mut TcpStream, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("délai dépassé en lisant la réponse".into());
        }
        stream.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(raw),
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.to_string()),
        }
        if raw.len() > MAX_RESPONSE {
            return Err(format!("réponse de plus de {} Mio", MAX_RESPONSE >> 20));
        }
    }
}

fn dechunk_bytes(mut s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(pos) = s.windows(2).position(|w| w == b"\r\n") {
        let size_line = String::from_utf8_lossy(&s[..pos]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let n = usize::from_str_radix(size_hex, 16).unwrap_or(0);
        let rest = &s[pos + 2..];
        if n == 0 || rest.len() < n {
            break;
        }
        out.extend_from_slice(&rest[..n]);
        s = &rest[n..];
        if let Some(after) = s.strip_prefix(b"\r\n") {
            s = after;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{dechunk_bytes, may_receive_token, read_all};
    use std::io::Write;
    use std::time::{Duration, Instant};

    #[test]
    fn le_jeton_ne_quitte_pas_le_reseau_prive() {
        for ip in ["127.0.0.1", "::1", "192.168.1.9", "10.0.0.4", "fd00::1", "::ffff:127.0.0.1"] {
            assert!(may_receive_token(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "2606:4700::1111", "::ffff:8.8.8.8", "172.32.0.1"] {
            assert!(!may_receive_token(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn une_reponse_au_compte_gouttes_respecte_le_delai_total() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let drip = std::thread::spawn(move || {
            while server.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let started = Instant::now();
        assert!(read_all(&mut client, started + Duration::from_millis(400)).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(client);
        drip.join().unwrap();
    }

    #[test]
    fn joins_chunks() {
        assert_eq!(dechunk_bytes(b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"), b"abcde");
        // Caractère UTF-8 coupé sur deux chunks.
        assert_eq!(
            String::from_utf8(dechunk_bytes(b"1\r\n\xc3\r\n1\r\n\xa9\r\n0\r\n\r\n")).unwrap(),
            "é"
        );
    }
}
