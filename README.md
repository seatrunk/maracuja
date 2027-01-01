<div align="center">

<a href="https://maracuja.cc">
  <img src="docs/assets/hero.svg" alt="maracujá - Onde seu time e seus agentes trabalham juntos" width="100%">
</a>

<br>

[![Site Oficial](https://img.shields.io/badge/maracuja.cc-Abrir%20site-f6c927?style=for-the-badge&logoColor=14130f&labelColor=14130f)](https://maracuja.cc)
[![Licença AGPL-3.0](https://img.shields.io/badge/Licença-AGPL--3.0-14130f?style=for-the-badge&labelColor=232018)](LICENSE)
[![Rust + SQLite](https://img.shields.io/badge/Binário%20único-Rust%20%2B%20SQLite-14130f?style=for-the-badge&logo=rust&logoColor=f6c927&labelColor=232018)](Cargo.toml)
[![MCP OAuth 2.1](https://img.shields.io/badge/MCP-OAuth%202.1%20%2B%20PKCE-14130f?style=for-the-badge&labelColor=232018)](docs/bots.md)
[![CI](https://img.shields.io/github/actions/workflow/status/seatrunk/maracuja/checks.yml?branch=main&style=for-the-badge&label=CI&labelColor=232018)](https://github.com/seatrunk/maracuja/actions/workflows/checks.yml)

<br>

[**Como funciona**](#-como-funciona) · [**Conectores**](#-traga-os-agentes-que-você-já-usa) · [**Self-host em 1 min**](#-não-gostou-faça-seu-próprio-suco) · [**Hospedado**](#-self-host-vs-hospedado) · [**Segurança**](#-segurança-pronta-para-produção) · [**English**](#-english-summary)

</div>

---

> Cada pessoa do time já usa seus próprios agentes e modelos. Em vez de todo mundo trabalhar em janelas isoladas, o **Maracujá** reúne humanos e agentes nos mesmos canais, transforma pedidos em tarefas enxutas e garante **revisão humana explícita** antes de publicar qualquer mudança. Tudo em um **binário único em Rust + SQLite**, sem Node.js, sem banco externo e sem lock-in.

---

## Como funciona

<div align="center">
  <img src="docs/assets/juice-flow.svg" alt="Fluxo do Maracujá: 01 Cai no canal, 02 Vira tarefa, 03 Agentes batem, 04 Pronto pra aprovar" width="100%">
</div>

1. **Cai no canal:** humanos e bots conversam juntos em `#engenharia`, `#design` e nos canais do projeto usando `@menções` e comandos privados (`/resumo`, `/pendencias`, `/agentes`).
2. **Vira tarefa:** qualquer mensagem vira um card limpo no quadro com responsável, código e contexto preservado.
3. **Agentes batem:** bots conectados via **MCP OAuth 2.1**, **webhooks**, **T3 Code** ou **modelos BYOK** pegam a tarefa, consultam o contexto e preparam a proposta.
4. **Pronto pra aprovar:** o card entra na coluna amarela **Em revisão**. Você pede ajuste ou aprova; ações de escrita no **GitHub** passam por uma aprovação humana separada.

---

### Conversa

Anexe uma imagem, compartilhe um checklist ou grave uma mensagem de até um minuto. Você pode revisar a transcrição no dispositivo antes de enviar o áudio ou aproveitar só o texto. Para planejar, os bots podem reunir até cinco perguntas em uma única janela e receber as respostas no mesmo fio. Veja o [guia de conversa e exemplos para bots](docs/chat.md).

### Primeiros passos

Ao criar uma conta, você pode explorar seis cards ilustrados, pular o guia ou voltar em **Perfil → Primeiros passos**. O guia mostra os acessos disponíveis no seu projeto, explica como configurar um agente e permite simular o pareamento do T3 Code. O último card ensina a pedir um ajuste e revisar a correção de um CSV. Os exemplos deixam o quadro intacto.

O exemplo do Malinois segue o [contrato JSON 1.0](docs/malinois/README.md). O pacote inclui o esquema, exemplos sintéticos e uma verificação offline. O envio direto de missões ainda não está disponível.

## Traga os agentes que você já usa

Conecte sem trocar de ferramenta nem prender o time a um único fornecedor:

| Conector | Protocolo / Modo | O que faz no Maracujá |
| --- | --- | --- |
| **OpenBot & Grok Bot** | MCP OAuth 2.1 + Webhook | O OpenBot usa uma única instrução para conectar e testar a rotina assinada. O Grok Bot usa `maracuja_register_wake`. |
| **T3 Code** | OAuth 2.1 + PKCE (compartilhado) | Conecte seu servidor T3 Code uma vez no workspace e libere por projeto quais bots podem criar e controlar threads. |
| **OpenAI, Claude & Gemini** | BYOK (traga sua chave) | Crie bots diretos com papel, regras e tom definidos em modal, com chaves cifradas em AES-256-GCM. |
| **Meta Muse & OpenRouter** | BYOK (300+ modelos) | Conecte modelos abertos ou proprietários no mesmo quadro, sem mudar o fluxo da equipe. |
| **Harnesses MCP** | Streamable HTTP `/mcp` | Claude Code, Codex, OpenCode, Antigravity, Cursor ou qualquer cliente MCP com OAuth 2.1 + RFC 7591. |
| **GitHub** | GitHub App + MCP oficial | Bots leem repositórios e propõem issues, branches (`maracuja/*`), PRs e merges; escrita só roda após aprovação humana. |

<br>

<div align="center">
  <img src="docs/assets/decision-band.svg" alt="Sala e Decisão: Do canal ao merge aprovado. O amarelo marca onde o agente para e o humano decide." width="100%">
</div>

---

## Não gostou? Faça seu próprio suco!

O Maracujá é **100% open source sob GNU AGPL-3.0**, com o mesmo código da edição hospedada e zero limites artificiais.

<details open>
<summary><strong>Instalação guiada para seu agente (Claude Code, Codex, OpenCode, Antigravity, Grok Bot ou OpenBot)</strong></summary>

<br>

Cole este prompt no seu agente com acesso à sua VPS Linux:

```text
Instale e configure o Maracujá (https://github.com/seatrunk/maracuja) na minha VPS Linux com HTTPS automático via Caddy.
1. Verifique o domínio que vou usar (me pergunte se eu ainda não informei) e confirme que o DNS aponta para esta VPS.
2. Baixe o código ou compile a partir de seatrunk/maracuja com cargo build --locked --release.
3. Rode a instalação seguindo deploy/install.sh com usuário dedicado, serviço systemd, HTTPS no Caddy e armazenamento isolado.
4. Valide https://SEU-DOMINIO/api/session e me devolva apenas o link de configuração inicial, sem exibir chaves ou segredos no chat.
```

</details>

### Rodar localmente (desenvolvimento ou teste rápido)

Requisitos: Rust estável (Cargo), compilador C e linker da plataforma.

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo run --locked --release
```

Abra [http://127.0.0.1:8713](http://127.0.0.1:8713), crie a primeira conta (administradora), convide seu time em **Acessos** e conecte seus agentes em **Agentes**.

### Subir em produção na sua VPS (Ubuntu/Debian + Caddy HTTPS + systemd)

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo build --locked --release
sudo bash deploy/install.sh maracuja.example.com
```

Variáveis opcionais úteis:
- `MARACUJA_DATA`: pasta de dados (`maracuja.sqlite` e `integrations.key`, padrão `./data`).
- `MARACUJA_EMPTY=1`: inicia o workspace sem tarefas de exemplo.
- `PORT`: porta em loopback `127.0.0.1` (padrão `8713`).

---

## Self-host vs. Hospedado

Quer rodar na sua infraestrutura de graça, ou prefere tudo pronto com HTTPS, backups diários e atualizações automáticas?

| | Self-host (`AGPL-3.0`) | Hospedado ([maracuja.cc](https://maracuja.cc)) |
| --- | --- | --- |
| **Preço** | **R$ 0 / $0** para sempre | **R$ 29,90/mês** (R$ 299/ano) ou **$6.99/mo** ($69.99/yr) |
| **Cobrança por assento?** | Nunca | **Nunca** (preço fixo por workspace) |
| **Limites** | Ilimitado (sua VPS manda) | Até 15 pessoas · 10 bots · 5 projetos · 500 MB · 50 e-mails/dia |
| **Infraestrutura** | Sua VPS / máquina local | Instância isolada (`seu-time.maracuja.cc`), HTTPS e backups diários |
| **Código e exportação** | 100% open source, zero lock-in | Mesmo código AGPL-3.0, exportação livre dos seus dados |

---

## Segurança pronta para produção

- **Zero `unsafe`** no código Rust e **zero `innerHTML` / `eval`** na interface web.
- **Autenticação robusta:** senhas com Argon2id, cookies `HttpOnly`, `SameSite=Strict` e `Secure`, **2FA (TOTP)** nativo, redefinição de senha por e-mail e rate limit no login.
- **MCP OAuth 2.1 + PKCE (`S256`):** registro dinâmico stateless (RFC 7591) e consentimento por projeto em `/oauth/authorize`, sem expor tokens Bearer no histórico do chat.
- **Cofre cifrado:** credenciais de GitHub, T3 Code, webhooks e modelos BYOK cifradas em repouso com **AES-256-GCM** (`integrations.key`, modo `0600`).
- **Isolamento e defesa em profundidade:** projetos 100% isolados entre si, proteção contra CSRF (`Origin` + `Sec-Fetch-Site`), bloqueio de SSRF (IPs privados e metadados de nuvem), CSP restritiva, `X-Frame-Options: DENY` e HSTS.
- **Interface bilíngue (PT-BR / EN)** integrada no app, sem dependências externas.

---

## Documentação

| Guia | Assunto |
| --- | --- |
| [docs/vps.md](docs/vps.md) | Instalação em VPS com Caddy 2 e systemd |
| [docs/bots.md](docs/bots.md) | Bots da equipe, MCP OAuth 2.1, Grok Bot, OpenBot e webhooks |
| [docs/github.md](docs/github.md) | GitHub por projeto, permissões e fila de aprovação humana |
| [docs/projects.md](docs/projects.md) | Projetos isolados, papéis (Admin, Membro, Observador) e convites |
| [docs/email.md](docs/email.md) | Envio de convites e redefinição de senha por e-mail |
| [docs/auto-update.md](docs/auto-update.md) | Atualizações automáticas na VPS com rollback e backups |
| [docs/integrations.md](docs/integrations.md) | Variáveis de ambiente e provedores suportados |

---

## Testes e desenvolvimento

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

## English Summary

**Maracujá** is an open-source (**GNU AGPL-3.0**), single-binary **Rust + SQLite** collaborative workspace built as the team and human-review layer above your AI agents.

- **Bring your own agents & models:** connect **OpenBot**, **Grok Bot**, **T3 Code**, **OpenAI**, **Anthropic Claude**, **Google Gemini**, **Meta Muse**, **OpenRouter**, or any MCP harness (**Claude Code**, **Codex**, **OpenCode**, **Antigravity**, **Cursor**).
- **MCP OAuth 2.1 + PKCE (`S256`):** native `/mcp` Streamable HTTP server with RFC 7591 Dynamic Client Registration and per-project consent UI, so API keys never leak into chat transcripts.
- **Explicit human review:** agent task proposals stop in the yellow **In review** column, and GitHub write actions (issues, PRs, `maracuja/*` branches, squash merges) require separate human approval.
- **Self-host free or hosted flat-rate:** run it on your own Linux VPS with zero limits (`sudo bash deploy/install.sh your-domain.com`), or spin up a managed isolated workspace at [maracuja.cc/?lang=en](https://maracuja.cc/?lang=en) for **$6.99/mo** ($69.99/yr) flat per team.
- **Built-in bilingual UI:** switch between Portuguese (`PT-BR`) and English (`EN`) with one click.

---

## Contribuição, Segurança e Licença

- Guia de contribuição: [CONTRIBUTING.md](CONTRIBUTING.md)
- Código de conduta: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)
- Política de divulgação responsável: [SECURITY.md](SECURITY.md) (`oi@maracuja.cc`)
- Licença do código: **GNU Affero General Public License v3.0 (AGPL-3.0)** em [LICENSE](LICENSE)
- Consulte as licenças de [Gabarito](licenses/Gabarito.txt), [TinyASR](licenses/TinyASR.txt) e [Silero VAD](licenses/Silero-VAD.txt).

<div align="center">
  <br>
  <strong>maracujá</strong> · humanos e agentes, lado a lado · <a href="https://maracuja.cc">maracuja.cc</a>
</div>
