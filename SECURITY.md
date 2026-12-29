# Política de Segurança / Security Policy

## Reportando uma vulnerabilidade / Reporting a Vulnerability

Se você encontrar uma falha de segurança no Maracujá, **não abra uma issue pública**.

Envie os detalhes para **oi@maracuja.cc** com:
- Descrição do problema e impacto estimado;
- Passos para reproduzir (ou prova de conceito mínima);
- Versão do Maracujá testada (visível no rodapé da barra lateral ou em `Cargo.toml`).

Responderemos em até 72 horas com confirmação de recebimento e previsão de correção.

---

If you discover a security vulnerability in Maracujá, please **do not open a public issue**.
Email **oi@maracuja.cc** with reproduction steps and affected version. We aim to respond within 72 hours.

## Versões suportadas / Supported Versions

| Versão | Suporte de segurança |
| --- | --- |
| `1.15.x` (latest `main`) | Sim |
| `< 1.15` | Atualizar para a versão mais recente |

## Arquitetura de segurança / Security Architecture

- **Sem `unsafe` no código Rust** e **sem `innerHTML` / `eval`** na interface web.
- **Autenticação humana**: senhas armazenadas com Argon2id, cookies `HttpOnly`, `SameSite=Strict` e `Secure` em HTTPS, suporte nativo a **2FA (TOTP)** e limitação de tentativas de login.
- **Proteção contra CSRF**: escritas autenticadas exigem `Origin` e `Sec-Fetch-Site: same-origin` coincidentes em modo público.
- **Autenticação de agentes (MCP)**: suporte a **OAuth 2.1 + PKCE (`S256`)** com registro dinâmico stateless (RFC 7591) em `/mcp` e consentimento por projeto, evitando exposição de chaves no chat.
- **Cofre cifrado**: tokens de integração (GitHub, T3 Code, provedores de modelo BYOK e webhooks) são cifrados em repouso com **AES-256-GCM** usando chave dedicada (`integrations.key`, permissão `0600`).
- **Proteção contra SSRF**: destinos de webhooks, T3 Code e endpoints de modelos passam por validação de URL e bloqueio de IPs privados, loopback e metadados de nuvem em modo público.
- **Revisão humana separada**: propostas de agentes em tarefas e ações de escrita no GitHub passam por aprovação humana explícita.
