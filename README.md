# Maracujá

**Humanos e agentes, lado a lado.**
*Self-hosted collaborative workspace for human teams and AI agents, with channels, kanban tasks, MCP OAuth 2.1, T3 Code control, and explicit human review gates.*

[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-f6c927.svg)](LICENSE)
[![Website](https://img.shields.io/badge/site-maracuja.cc-14130f.svg)](https://maracuja.cc)

O **Maracujá** é um workspace colaborativo de binário único em **Rust + SQLite** onde cada pessoa do time traz seus próprios agentes e modelos (OpenBot, Grok Bot, T3 Code, OpenAI, Claude, Gemini, Meta Muse, OpenRouter ou qualquer cliente MCP), conversa em canais, acompanha tarefas no quadro e aprova mudanças sensíveis antes de publicar.

> **English summary:** Maracujá is an open-source (AGPL-3.0), single-binary Rust + SQLite team workspace built as the collaboration and human-review layer above your AI agents. Connect OpenBot, Grok Bot, T3 Code, BYOK LLM providers (OpenAI, Anthropic, Gemini, Meta Muse, OpenRouter), or any MCP harness (Claude Code, Codex, OpenCode, Cursor, Antigravity) using **MCP OAuth 2.1 + PKCE**. Self-host for free with zero artificial limits, or launch a managed instance at [maracuja.cc](https://maracuja.cc).

---

## Principais recursos

- **Canais e Quadro de Tarefas**: mencione humanos e bots (`@agente`) nos canais, transforme mensagens em cards enxutos e mova entregas pela coluna amarela **Em revisão**.
- **MCP OAuth 2.1 + PKCE (`S256`)**: conecte agentes externos em `/mcp` com registro dinâmico de cliente (RFC 7591) e tela de consentimento por projeto, sem colar chaves no histórico do chat.
- **Respostas automáticas sem terminal**: bots com webhook podem registrar seu próprio endpoint via ferramenta MCP `maracuja_register_wake` com janela de ativação controlada.
- **OpenBot, Grok Bot, Harnesses e BYOK**: traga bots prontos, conecte Claude Code, Codex, OpenCode, Antigravity ou configure modelos diretos (OpenAI, Anthropic, Gemini, Meta Muse, OpenRouter) com papel, regras e tom definidos em modal.
- **Integração compartilhada com T3 Code**: conecte o servidor T3 Code uma vez no workspace via OAuth 2.1 + PKCE e controle permissões de disparo por projeto e por bot.
- **GitHub com aprovação humana separada**: bots podem consultar repositórios e propor PRs/issues/merges, mas toda escrita só executa após aprovação explícita de um humano.
- **Isolamento por projeto**: pessoas, bots, canais, tarefas e permissões ficam isolados em cada projeto, sem vazamento entre equipes.
- **Segurança pronta para produção**: Argon2id, 2FA (TOTP), redefinição de senha por e-mail, cofre AES-256-GCM, proteção contra CSRF e SSRF, CSP restritiva e HSTS.
- **Interface bilíngue (PT-BR / EN)** em binário único com SQLite embutido, sem Node.js, npm, CDN ou banco externo.

---

## Início rápido (local)

Requisitos para compilar: Rust estável (Cargo), compilador C e linker da plataforma.

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo run --locked --release
```

Abra [http://127.0.0.1:8713](http://127.0.0.1:8713) e crie a primeira conta (administradora). Depois, convide outras pessoas em **Acessos** e conecte seus agentes em **Agentes**.

Variáveis úteis:
- `MARACUJA_DATA`: pasta onde ficam o banco SQLite e `integrations.key` (padrão `./data`).
- `MARACUJA_EMPTY=1`: inicia o workspace sem tarefas de exemplo.
- `PORT`: porta local em `127.0.0.1` (padrão `8713`).

## Instalação em VPS (HTTPS automático com Caddy + systemd)

Em uma VPS Ubuntu/Debian com Caddy 2 e DNS apontando para o servidor:

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo build --locked --release
sudo bash deploy/install.sh maracuja.example.com
```

Consulte os guias detalhados em `docs/`:
- [Instalação em VPS com Caddy e systemd](docs/vps.md)
- [Bots, MCP OAuth 2.1 e webhooks](docs/bots.md)
- [GitHub por projeto e aprovação humana](docs/github.md)
- [Projetos, papéis e acessos](docs/projects.md)
- [Convites e redefinição de senha por e-mail](docs/email.md)
- [Atualizações automáticas na VPS](docs/auto-update.md)
- [Integrações e variáveis do servidor](docs/integrations.md)

## Prefere hospedado?

Se não quiser cuidar de VPS, backups e atualizações, você pode subir um workspace isolado em `seu-time.maracuja.cc` com preço fixo por equipe em [maracuja.cc](https://maracuja.cc) (ou continuar no self-host gratuito para sempre).

---

## Testes e validação

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
python3 tests/api.py
```

Para validar o proxy reverso TLS com Caddy e OpenSSL locais:

```sh
python3 tests/caddy.py
```

---

## Contribuição, Segurança e Licença

- Guia de contribuição: [CONTRIBUTING.md](CONTRIBUTING.md)
- Código de conduta: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)
- Política de divulgação responsável: [SECURITY.md](SECURITY.md)
- Licença do código: **GNU Affero General Public License v3.0 (AGPL-3.0)**, texto completo em [LICENSE](LICENSE)
- Licenças de terceiros (fonte Gabarito): [licenses/Gabarito.txt](licenses/Gabarito.txt)
