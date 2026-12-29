// Centralized outbound URL validation and SSRF protection for user-configured endpoints.
use super::*;
use reqwest::Url;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

fn is_blocked_v4(ip: Ipv4Addr) -> bool {
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        // Shared address space (CGNAT 100.64.0.0/10)
        || (ip.octets()[0] == 100 && (ip.octets()[1] & 0b1100_0000) == 64)
}

fn is_blocked_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_v4(v4);
    }
    ip.is_loopback()
        || ip.is_multicast()
        || ip.is_unspecified()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
}

pub(crate) fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => is_blocked_v6(v6),
    }
}

pub(crate) fn parse_endpoint(raw: &str, public: bool) -> Result<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err(Error(400, "Informe uma URL válida."));
    }
    let url = Url::parse(trimmed).map_err(|_| Error(400, "URL inválida."))?;
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err(Error(400, "Use a URL sem credenciais ou fragmentos."));
    }
    let host = url
        .host_str()
        .ok_or(Error(400, "URL sem endereço de servidor."))?;
    let local = matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1");
    if public {
        if url.scheme() != "https" || local {
            return Err(Error(
                400,
                "Em ambiente público, informe um endereço HTTPS externo.",
            ));
        }
        if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>()
            && is_blocked_ip(ip)
        {
            return Err(Error(400, "Endereço de rede privada não permitido."));
        }
    } else if !(url.scheme() == "https" || (local && url.scheme() == "http")) {
        return Err(Error(400, "Use HTTPS ou HTTP em localhost/127.0.0.1."));
    }
    Ok(url)
}

/// Validates syntax and (when `public` is true) resolves DNS to block private/loopback/metadata IPs.
pub(crate) async fn validate_url(raw: &str, public: bool) -> Result<Url> {
    let url = parse_endpoint(raw, public)?;
    if public {
        let host = url.host_str().ok_or(Error(400, "URL sem endereço."))?;
        let port = url.port_or_known_default().unwrap_or(443);
        let addrs = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::lookup_host((host, port)),
        )
        .await
        .map_err(|_| Error(400, "Tempo esgotado ao resolver o endereço informado."))?
        .map_err(|_| Error(400, "Não foi possível resolver o endereço informado."))?;
        let mut count = 0usize;
        for addr in addrs {
            count += 1;
            if is_blocked_ip(addr.ip()) {
                return Err(Error(400, "Endereço de rede privada não permitido."));
            }
        }
        if count == 0 {
            return Err(Error(400, "Endereço sem destino válido."));
        }
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_and_metadata_ips() {
        for raw in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.1",
            "192.168.1.10",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
        ] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_blocked_ip(ip), "{raw} should be blocked");
        }
        for raw in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "2606:4700:4700::1111",
        ] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(!is_blocked_ip(ip), "{raw} should be allowed");
        }
    }

    #[test]
    fn public_mode_rejects_local_and_http() {
        assert!(parse_endpoint("http://127.0.0.1:8713/mcp", true).is_err());
        assert!(parse_endpoint("https://localhost/mcp", true).is_err());
        assert!(parse_endpoint("http://api.openai.com/v1/chat/completions", true).is_err());
        assert!(parse_endpoint("https://user:pass@api.openai.com/v1", true).is_err());
        assert!(parse_endpoint("https://169.254.169.254/latest", true).is_err());
        assert!(parse_endpoint("https://api.openai.com/v1/chat/completions", true).is_ok());
        assert!(parse_endpoint("http://127.0.0.1:11434/v1/chat/completions", false).is_ok());
    }
}
