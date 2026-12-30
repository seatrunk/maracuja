// The upstream socket is always loopback. A public site accepts only the
// configured HTTPS origin, with Host and X-Forwarded-Proto supplied by Caddy.
use super::*;
use axum::http::Method;
use std::collections::VecDeque;
use std::time::Instant;

pub struct Site {
    pub port: u16,
    pub public: Option<String>,
    pub setup: Option<String>,
    attempts: Mutex<VecDeque<Instant>>,
}

impl Site {
    pub fn load(port: u16) -> std::result::Result<Self, String> {
        let public = match env::var("MARACUJA_PUBLIC_ORIGIN") {
            Ok(value) => {
                let url = reqwest::Url::parse(&value).map_err(|_| "Origem pública inválida")?;
                if url.scheme() != "https"
                    || url.origin().ascii_serialization() != value
                    || url.domain().is_none()
                {
                    return Err(
                        "Use uma origem HTTPS sem caminho, barra final ou credenciais".into(),
                    );
                }
                Some(value)
            }
            Err(env::VarError::NotPresent) => None,
            Err(_) => return Err("Origem pública inválida".into()),
        };
        let setup = if public.is_some() {
            let code = env::var("MARACUJA_SETUP_CODE").unwrap_or_default();
            if code.len() != 64 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(
                    "Defina MARACUJA_SETUP_CODE com 32 bytes aleatórios em hexadecimal".into(),
                );
            }
            Some(code)
        } else {
            None
        };
        Ok(Self {
            port,
            public,
            setup,
            attempts: Mutex::default(),
        })
    }

    pub fn accepts(&self, req: &Request) -> bool {
        let h = req.headers();
        let host = h.get("host").and_then(|v| v.to_str().ok()).unwrap_or("");
        let path = req.uri().path();
        let bot = matches!(
            path,
            "/mcp" | "/mcp/watch" | "/mcp/pending" | "/hooks/openbot/pair"
        ) || path.starts_with("/hooks/github/");
        if bot
            && (h.contains_key("origin") || h.contains_key("cookie") || req.uri().query().is_some())
        {
            return false;
        }
        let oauth_public = matches!(
            path,
            "/.well-known/oauth-protected-resource"
                | "/.well-known/oauth-protected-resource/mcp"
                | "/.well-known/oauth-authorization-server"
                | "/oauth/register"
                | "/oauth/token"
        );
        if oauth_public && h.contains_key("cookie") {
            return false;
        }
        let oauth_authorize = req.method() == Method::GET && path == "/oauth/authorize";
        let write = !bot && !oauth_public && !matches!(*req.method(), Method::GET | Method::HEAD);
        if let Some(origin) = &self.public {
            if host != &origin[8..] || !h.get("x-forwarded-proto").is_some_and(|v| v == "https") {
                return false;
            }
            if oauth_public {
                return true;
            }
            if oauth_authorize {
                return h.get("origin").is_none();
            }
            return (!write || h.contains_key("origin"))
                && h.get("origin")
                    .is_none_or(|v| v.as_bytes() == origin.as_bytes())
                && (!write || h.get("sec-fetch-site").is_none_or(|v| v == "same-origin"));
        }
        // GitHub and MCP OAuth arrive via top-level navigation.
        // All authenticated state changes remain same-origin POSTs.
        let callback = req.method() == Method::GET
            && (oauth_authorize
                || (path == "/"
                    && h.get("sec-fetch-mode").is_some_and(|v| v == "navigate")
                    && req
                        .uri()
                        .query()
                        .is_some_and(|q| q.split('&').any(|p| p.starts_with("state=")))));
        let local_host = host == format!("127.0.0.1:{}", self.port)
            || host == format!("localhost:{}", self.port);
        if !local_host {
            return false;
        }
        if oauth_public {
            return true;
        }
        h.get("origin")
            .is_none_or(|v| v.as_bytes() == format!("http://{host}").as_bytes())
            && (callback || h.get("sec-fetch-site").is_none_or(|v| v != "cross-site"))
    }

    // Cap work before Argon2. Don't rely on untrusted client IP headers.
    pub fn check_login_rate(&self) -> Result<()> {
        if self.public.is_none() {
            return Ok(());
        }
        let mut log = self
            .attempts
            .lock()
            .map_err(|_| Error(500, "Serviço indisponível."))?;
        while log
            .front()
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(60))
        {
            log.pop_front();
        }
        if log.len() >= 30 {
            return Err(Error(429, "Limite de acesso. Aguarde um minuto."));
        }
        log.push_back(Instant::now());
        Ok(())
    }

    pub fn cookie(&self, token: &str, age: u32) -> String {
        let secure = if self.public.is_some() {
            "; Secure"
        } else {
            ""
        };
        format!("maracuja={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={age}{secure}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public() -> Site {
        Site {
            port: 8713,
            public: Some("https://maracuja.example".into()),
            setup: Some("a".repeat(64)),
            attempts: Mutex::default(),
        }
    }

    #[test]
    fn requires_configured_host_and_https_origin_for_writes() {
        let site = public();
        let send = |host: &str, proto: &str, origin: &str| {
            let req = Request::post("/api/session")
                .header("host", host)
                .header("x-forwarded-proto", proto)
                .header("origin", origin)
                .body(axum::body::Body::empty())
                .unwrap();
            site.accepts(&req)
        };
        let origin = "https://maracuja.example";
        assert!(send("maracuja.example", "https", origin));
        assert!(!send("127.0.0.1:8713", "https", origin));
        assert!(!send("maracuja.example", "http", origin));
        assert!(!send("maracuja.example", "https", "https://api.example"));
    }
    #[test]
    fn limits_login_work() {
        let site = public();
        for _ in 0..30 {
            site.check_login_rate().unwrap();
        }
        assert_eq!(site.check_login_rate().unwrap_err().0, 429);
    }
}
