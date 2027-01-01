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

[**Português**](#português) · [**English**](#english) · [**简体中文**](#简体中文) · [**繁體中文**](#繁體中文)

[**Como funciona**](#como-funciona) · [**Conectores**](#traga-os-agentes-que-você-já-usa) · [**Self-host**](#não-gostou-faça-seu-próprio-suco) · [**Hospedado**](#self-host-vs-hospedado) · [**Segurança**](#segurança-pronta-para-produção)

</div>

---

## Português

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
| **T3 Code** | OAuth 2.1 + PKCE (compartilhado) | Conecte seu servidor T3 Code uma vez no workspace e libere por projeto quais bots podem criar e controlar threads. Em conexões compatíveis, informe o ID da instância configurada e o do modelo. |
| **OpenAI, Claude & Gemini** | BYOK (traga sua chave) | Crie bots diretos com papel, regras e tom definidos em modal, com chaves cifradas em AES-256-GCM. |
| **DeepSeek e Qwen** | BYOK · Chat Completions | Escolha um modelo sugerido ou digite o ID exato. No Qwen, use chave e URL do Model Studio da mesma região e workspace. |
| **Personalizado ou local** | OpenAI Chat Completions ou Anthropic Messages | Escolha o protocolo e um modelo com suporte a ferramentas. Informe a URL completa ou a base até `/v1`. Endereços locais exigem servidor próprio. |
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
- **Interface em português, inglês e chinês simplificado** integrada no app, sem dependências externas.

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

---

[**Português**](#português) · [**English**](#english) · [**简体中文**](#简体中文) · [**繁體中文**](#繁體中文)

## English

[How it works](#how-it-works) · [Connectors](#use-your-existing-agents) · [Self-hosting](#make-your-own-juice) · [Hosted plan](#self-hosted-or-managed) · [Security](#production-security) · [Documentation](#documentation)

> Your teammates already have their own agents and models. **Maracujá** brings everyone into the same channels, turns requests into focused tasks and requires **explicit human review** before publishing changes. A single **Rust + SQLite** binary runs the workspace. It needs no Node.js runtime or external database, and you can move your data whenever you like.

### How it works

1. **Start in a channel.** People and bots use `@mentions` and private commands such as `/resumo`, `/pendencias` and `/agentes` in `#engenharia`, `#design` and other project channels.
2. **Turn a message into a task.** Any message can become a board card with an assignee, an ID and the original context.
3. **Let agents work.** Bots connected through **MCP OAuth 2.1**, **webhooks**, **T3 Code** or **your own model keys (BYOK)** pick up the task, check the context and prepare a proposal.
4. **Review the result.** The card moves to the yellow **In review** column. Request a revision or approve it. Writing to **GitHub** requires separate human approval.

#### Chat

Attach an image, share a checklist or record up to one minute of audio. Review the transcript on your device before sending the recording or send just the text. When planning work, bots can ask up to five questions in one dialog and collect the answers in the same thread. See the [chat guide and examples for bots](docs/chat.md).

#### Getting started

After creating an account, you can explore six illustrated cards, skip the guide or reopen it under **Profile → Getting started**. Check your project permissions, learn to set up an agent and try a simulated T3 Code pairing. The last card walks you through requesting a change and reviewing a CSV fix. The examples leave your board untouched.

The Malinois example follows the [JSON 1.0 contract](docs/malinois/README.md). The package includes a schema, synthetic examples and an offline check. Direct mission submission is still unavailable.

### Use your existing agents

Connect the tools you already use and choose providers independently across the team.

| Connector | Protocol or mode | What you can do in Maracujá |
| --- | --- | --- |
| **OpenBot & Grok Bot** | MCP OAuth 2.1 + webhook | Connect OpenBot and test its signed routine with a single instruction. Grok Bot uses `maracuja_register_wake`. |
| **T3 Code** | Shared OAuth 2.1 + PKCE | Connect the server once per workspace and decide which bots can create and control threads in each project. On compatible connections, select a configured instance by ID and enter its model ID. |
| **OpenAI, Claude & Gemini** | BYOK | Define the bot's role, rules and tone in the setup dialog. Keys are encrypted with AES-256-GCM. |
| **DeepSeek & Qwen** | BYOK · Chat Completions | Choose a suggested model or enter its exact ID. For Qwen, use a Model Studio key and endpoint from the same region and workspace. |
| **Custom or local** | OpenAI Chat Completions or Anthropic Messages | Choose a protocol and a model that supports tools. Enter the full URL or a base ending in `/v1`. Local addresses require self-hosting. |
| **Meta Muse & OpenRouter** | BYOK · 300+ models | Use open and proprietary models on the same board while keeping your team's workflow. |
| **MCP clients** | Streamable HTTP `/mcp` | Connect Claude Code, Codex, OpenCode, Antigravity, Cursor or any MCP client supporting OAuth 2.1 and RFC 7591. |
| **GitHub** | GitHub App + official MCP | Bots read repositories and propose issues, `maracuja/*` branches, pull requests and merges. A human must approve each write. |

### Make your own juice

Maracujá is **fully open source under GNU AGPL-3.0**. Self-hosting gives you the same code as the hosted edition, with no artificial limits.

<details open>
<summary><strong>Guided installation with Claude Code, Codex, OpenCode, Antigravity, Grok Bot or OpenBot</strong></summary>

Give this prompt to an agent with access to your Linux VPS.

```text
Install and configure Maracujá (https://github.com/seatrunk/maracuja) on my Linux VPS with automatic HTTPS through Caddy.
1. Check which domain to use. Ask me if I haven't supplied it yet. Confirm that DNS points to this VPS.
2. Download the source code or build from seatrunk/maracuja with cargo build --locked --release.
3. Follow deploy/install.sh to set up a dedicated user, a systemd service, HTTPS through Caddy and isolated storage.
4. Check https://YOUR-DOMAIN/api/session and return only the initial setup link. Keep keys and secrets out of the chat.
```

</details>

#### Run locally for development or a quick test

Install stable Rust with Cargo, a C compiler and a linker for your platform.

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo run --locked --release
```

Open [http://127.0.0.1:8713](http://127.0.0.1:8713), create the first administrator account, invite your team under **Access** and connect bots under **Agents**.

#### Deploy to an Ubuntu or Debian VPS with Caddy HTTPS and systemd

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo build --locked --release
sudo bash deploy/install.sh maracuja.example.com
```

Optional environment variables

- `MARACUJA_DATA` sets the directory for `maracuja.sqlite` and `integrations.key`. It defaults to `./data`.
- `MARACUJA_EMPTY=1` starts the workspace without sample tasks.
- `PORT` sets the port on loopback address `127.0.0.1`. The default is `8713`.

### Self-hosted or managed

Run it free on your own infrastructure or get a managed workspace with HTTPS, daily backups and automatic updates.

| | Self-hosted (`AGPL-3.0`) | Managed ([maracuja.cc](https://maracuja.cc/?lang=en)) |
| --- | --- | --- |
| **Price** | **R$0 / US$0** forever | **R$29.90/month** (R$299/year) or **US$6.99/month** (US$69.99/year) |
| **Per-seat fees** | None | None. A flat rate covers the entire workspace. |
| **Limits** | Only the capacity of your VPS | Up to 15 people, 10 bots, 5 projects, 500 MB and 50 emails a day |
| **Infrastructure** | Your VPS or local machine | An isolated instance (`your-team.maracuja.cc`), HTTPS and daily backups |
| **Source and export** | Fully open source, no lock-in | Same AGPL-3.0 code and unrestricted data export |

### Production security

- The Rust code contains no `unsafe` blocks. The web interface uses neither `innerHTML` nor `eval`.
- **Authentication** uses Argon2id for passwords, `HttpOnly`, `SameSite=Strict` and `Secure` cookies, built-in **TOTP two-factor authentication**, email password resets and login rate limits.
- **MCP OAuth 2.1 + PKCE (`S256`)** supports stateless dynamic registration (RFC 7591) and per-project consent at `/oauth/authorize`. Bearer tokens stay out of chat history.
- **Encrypted storage** protects GitHub, T3 Code, webhook and BYOK credentials at rest with **AES-256-GCM** (`integrations.key`, mode `0600`).
- **Project isolation and layered safeguards** include CSRF checks (`Origin` and `Sec-Fetch-Site`), SSRF protection for private IPs and cloud metadata, a restrictive CSP, `X-Frame-Options: DENY` and HSTS.
- The app includes **Brazilian Portuguese, English and Simplified Chinese** with no external language dependencies.

### Documentation

| Guide | Topic |
| --- | --- |
| [docs/vps.md](docs/vps.md) | Installing on a VPS with Caddy 2 and systemd |
| [docs/bots.md](docs/bots.md) | Team bots, MCP OAuth 2.1, Grok Bot, OpenBot and webhooks |
| [docs/github.md](docs/github.md) | GitHub by project, permissions and the human approval queue |
| [docs/projects.md](docs/projects.md) | Isolated projects, administrator, member and viewer roles, and invitations |
| [docs/email.md](docs/email.md) | Invitations and password resets by email |
| [docs/auto-update.md](docs/auto-update.md) | Automatic VPS updates, rollback and backups |
| [docs/integrations.md](docs/integrations.md) | Environment variables and supported providers |

### Testing and development

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
python3 tests/api.py
```

To test the TLS reverse proxy, install Caddy and OpenSSL locally and run the following command.

```sh
python3 tests/caddy.py
```

### Contributing, security and licensing

- Read the [contribution guide](CONTRIBUTING.md) and [code of conduct](CODE_OF_CONDUCT.md).
- Follow the [responsible disclosure policy](SECURITY.md) or contact `oi@maracuja.cc`.
- The code is licensed under the **GNU Affero General Public License v3.0 (AGPL-3.0)**. See [LICENSE](LICENSE).
- See the licenses for [Gabarito](licenses/Gabarito.txt), [TinyASR](licenses/TinyASR.txt) and [Silero VAD](licenses/Silero-VAD.txt).

**maracujá** · People and agents, side by side · [maracuja.cc](https://maracuja.cc/?lang=en)

---

[**Português**](#português) · [**English**](#english) · [**简体中文**](#简体中文) · [**繁體中文**](#繁體中文)

## 简体中文

[工作流程](#工作流程) · [连接器](#接入你常用的智能体) · [自行部署](#自己动手榨杯果汁) · [托管服务](#自行部署与托管服务) · [安全](#生产环境安全) · [文档](#使用文档)

> 团队成员各有常用的智能体和模型。**Maracujá** 让大家与智能体在同一频道中协作，把请求整理成目标明确的任务，并在发布任何改动前要求**人工审核确认**。整个工作区只需一个基于 **Rust 和 SQLite** 的可执行文件，无需 Node.js 或外部数据库，数据也可以自由迁移。

### 工作流程

1. **在频道里讨论。** 团队成员和机器人在 `#engenharia`、`#design` 等项目频道里通过 `@提及` 交流，也可使用 `/resumo`、`/pendencias` 和 `/agentes` 等私密命令。
2. **将消息转为任务。** 任何消息都可以变成看板上的卡片，保留负责人、任务编号和原始上下文。
3. **智能体接手。** 通过 **MCP OAuth 2.1**、**webhook**、**T3 Code** 或**自带密钥的模型（BYOK）**接入的机器人领取任务、查看上下文并准备方案。
4. **由你审核。** 卡片进入黄色的「**待审核**」栏。你可以要求修改或批准。向 **GitHub** 写入内容需要单独获得人工批准。

#### 聊天

你可以添加图片、分享清单，或录制最长一分钟的语音消息。发送前可以在本机上检查转写内容，选择发送录音或仅发送文字。规划任务时，机器人可以在一个窗口里提出最多五个问题，并在同一条对话中接收回答。参阅[聊天指南和机器人示例](docs/chat.md)。

#### 入门指南

创建账号后，你可以浏览六张图文卡片，也可以先跳过，之后从「**个人资料 → 入门指南**」重新打开。指南介绍你在项目中的权限、如何配置智能体，还能模拟 T3 Code 配对。最后一张卡片演示如何提出修改要求并审核 CSV 文件的修正结果。示例不会改变实际看板。

Malinois 示例遵循 [JSON 1.0 接口约定](docs/malinois/README.md)，包含数据结构定义、模拟示例和离线验证工具。目前还不能直接发送任务。

### 接入你常用的智能体

保留现有工具，团队成员可以各自选择合适的服务提供商。

| 连接器 | 协议或模式 | 在 Maracujá 中的用途 |
| --- | --- | --- |
| **OpenBot 和 Grok Bot** | MCP OAuth 2.1 + webhook | 通过一条指令连接 OpenBot 并测试带签名的自动化流程。Grok Bot 使用 `maracuja_register_wake`。 |
| **T3 Code** | 共享 OAuth 2.1 + PKCE | 每个工作区只需连接一次服务器，然后按项目指定哪些机器人可以创建和管理会话。若连接支持实例选择，可填写已配置的实例 ID 和模型 ID。 |
| **OpenAI、Claude 和 Gemini** | 自带密钥（BYOK） | 在设置窗口中定义机器人的角色、规则和语气。密钥使用 AES-256-GCM 加密。 |
| **DeepSeek 和通义千问 Qwen** | BYOK · Chat Completions | 选择推荐模型或输入准确的模型 ID。使用 Qwen 时，请从阿里云百炼的同一地域和工作空间获取密钥和接口地址。 |
| **自定义或本地接口** | OpenAI Chat Completions 或 Anthropic Messages | 选择协议和支持工具调用的模型，填写完整地址或以 `/v1` 结尾的基础地址。只有自行部署时才能使用本地地址。 |
| **Meta Muse 和 OpenRouter** | BYOK · 300 多种模型 | 在同一看板上使用开放模型和专有模型，保留团队现有的工作流程。 |
| **MCP 客户端** | Streamable HTTP `/mcp` | 支持 Claude Code、Codex、OpenCode、Antigravity、Cursor 及其他兼容 OAuth 2.1 和 RFC 7591 的 MCP 客户端。 |
| **GitHub** | GitHub App + 官方 MCP | 机器人可以读取仓库，提议创建议题、`maracuja/*` 分支、拉取请求或执行合并。每次写入都需要人工批准。 |

### 自己动手榨杯果汁

Maracujá 按 **GNU AGPL-3.0 协议完全开源**，自行部署版和托管版使用同一份代码，没有人为设置的用量限制。

<details open>
<summary><strong>让 Claude Code、Codex、OpenCode、Antigravity、Grok Bot 或 OpenBot 协助安装</strong></summary>

将以下提示词发给有权访问你的 Linux VPS 的智能体。

```text
请在我的 Linux VPS 上安装并配置 Maracujá（https://github.com/seatrunk/maracuja），通过 Caddy 自动启用 HTTPS。
1. 确认要使用的域名。如果我还没提供，请先问我。检查 DNS 是否指向这台 VPS。
2. 下载源代码，或在 seatrunk/maracuja 中执行 cargo build --locked --release 进行编译。
3. 按照 deploy/install.sh 的说明安装，使用专用用户、systemd 服务、Caddy HTTPS 和独立存储。
4. 检查 https://YOUR-DOMAIN/api/session，只把初始设置链接发给我。不要在聊天中显示任何密钥或机密信息。
```

</details>

#### 在本地开发或快速测试

请先安装稳定版 Rust（含 Cargo）、C 编译器和适用于当前平台的链接器。

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo run --locked --release
```

打开 [http://127.0.0.1:8713](http://127.0.0.1:8713)，创建第一个管理员账号。在「**访问管理**」中邀请团队成员，在「**智能体**」中连接机器人。

#### 在 Ubuntu 或 Debian VPS 上使用 Caddy HTTPS 和 systemd 部署到生产环境

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo build --locked --release
sudo bash deploy/install.sh maracuja.example.com
```

可选环境变量

- `MARACUJA_DATA` 指定存放 `maracuja.sqlite` 和 `integrations.key` 的目录，默认为 `./data`。
- `MARACUJA_EMPTY=1` 启动工作区时不创建示例任务。
- `PORT` 指定回环地址 `127.0.0.1` 上的监听端口，默认为 `8713`。

### 自行部署与托管服务

可以在自己的设备上免费运行，也可以使用包含 HTTPS、每日备份和自动更新的托管服务。

| | 自行部署（`AGPL-3.0`） | 托管服务（[maracuja.cc](https://maracuja.cc/?lang=zh)） |
| --- | --- | --- |
| **价格** | 永久免费（R$0 / US$0） | **每月 29.90 巴西雷亚尔**（每年 299 巴西雷亚尔）或**每月 6.99 美元**（每年 69.99 美元） |
| **按人数收费** | 不收取 | 不收取，每个工作区按固定价格计费 |
| **用量限制** | 仅受 VPS 容量限制 | 最多 15 名成员、10 个机器人、5 个项目、500 MB 存储空间，每天最多发送 50 封邮件 |
| **基础设施** | 自有 VPS 或本地计算机 | 独立实例（`your-team.maracuja.cc`）、HTTPS 和每日备份 |
| **代码与导出** | 完全开源，可自由迁移 | 使用相同的 AGPL-3.0 代码，数据可自由导出 |

### 生产环境安全

- Rust 代码不使用 `unsafe`，网页界面不使用 `innerHTML` 或 `eval`。
- **身份验证**采用 Argon2id 处理密码，Cookie 设置了 `HttpOnly`、`SameSite=Strict` 和 `Secure`。内置 **TOTP 双重验证**，支持通过邮件重置密码，并限制登录频率。
- **MCP OAuth 2.1 + PKCE（`S256`）**支持无状态动态注册（RFC 7591）和通过 `/oauth/authorize` 按项目授权。Bearer 令牌不会出现在聊天记录中。
- **加密存储**使用 **AES-256-GCM** 保护 GitHub、T3 Code、webhook 和 BYOK 模型的凭据。密钥文件为 `integrations.key`，权限为 `0600`。
- **项目隔离和多层防护**包括 CSRF 检查（`Origin` 和 `Sec-Fetch-Site`）、针对私有 IP 和云端元数据的 SSRF 防护、严格的 CSP、`X-Frame-Options: DENY` 和 HSTS。
- 应用内置**巴西葡萄牙语、英语和简体中文**，无需外部语言包。

### 使用文档

| 指南 | 内容 |
| --- | --- |
| [docs/vps.md](docs/vps.md) | 使用 Caddy 2 和 systemd 在 VPS 上安装 |
| [docs/bots.md](docs/bots.md) | 团队机器人、MCP OAuth 2.1、Grok Bot、OpenBot 和 webhook |
| [docs/github.md](docs/github.md) | 按项目配置 GitHub、权限和人工审批队列 |
| [docs/projects.md](docs/projects.md) | 项目隔离、管理员、成员和观察者角色及邀请 |
| [docs/email.md](docs/email.md) | 通过邮件发送邀请和重置密码 |
| [docs/auto-update.md](docs/auto-update.md) | VPS 自动更新、回滚和备份 |
| [docs/integrations.md](docs/integrations.md) | 环境变量和支持的服务提供商 |

### 测试与开发

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
python3 tests/api.py
```

要验证 TLS 反向代理，请在本地安装 Caddy 和 OpenSSL 后运行以下命令。

```sh
python3 tests/caddy.py
```

### 参与贡献、安全与许可

- 参阅[贡献指南](CONTRIBUTING.md)和[行为准则](CODE_OF_CONDUCT.md)。
- 请按[负责任的漏洞披露政策](SECURITY.md)报告安全问题，联系邮箱为 `oi@maracuja.cc`。
- 代码采用 **GNU Affero General Public License v3.0（AGPL-3.0）**，详见 [LICENSE](LICENSE)。
- 请参阅 [Gabarito](licenses/Gabarito.txt)、[TinyASR](licenses/TinyASR.txt) 和 [Silero VAD](licenses/Silero-VAD.txt) 的许可证。

**maracujá** · 人与智能体并肩协作 · [maracuja.cc](https://maracuja.cc/?lang=zh)

---

[**Português**](#português) · [**English**](#english) · [**简体中文**](#简体中文) · [**繁體中文**](#繁體中文)

## 繁體中文

[協作流程](#協作流程) · [連接器](#串接你慣用的智慧代理) · [自行架設](#自己動手榨杯果汁) · [代管方案](#自行架設與代管方案) · [安全性](#正式環境的安全性) · [文件](#使用文件)

> 團隊成員各有慣用的智慧代理與模型。**Maracujá** 讓大家和智慧代理在同一個頻道中協作，將需求整理成明確的任務。發布任何變更前，都需要**由人員明確審核**。只要一個以 **Rust 和 SQLite** 建置的執行檔就能運作，無須安裝 Node.js 或外部資料庫，資料也可自由移轉。

### 協作流程

1. **在頻道裡討論。** 成員和機器人可在 `#engenharia`、`#design` 等專案頻道中使用 `@提及` 互動，也能使用 `/resumo`、`/pendencias` 和 `/agentes` 等私人指令。
2. **將訊息轉成任務。** 任何訊息都能變成看板上的卡片，保留負責人、任務編號和原始脈絡。
3. **交給智慧代理處理。** 透過 **MCP OAuth 2.1**、**webhook**、**T3 Code** 或**自備金鑰的模型（BYOK）**串接的機器人會接手任務，查閱相關內容並準備提案。
4. **由你審核。** 卡片會移至黃色的「**待審核**」欄。你可以要求修改或核准。寫入 **GitHub** 前還要另外取得人工核准。

#### 聊天

你可以附上圖片、分享檢查清單，或錄製最長一分鐘的語音訊息。傳送前可以在自己的裝置上檢查轉錄內容，再決定要傳送錄音或只傳送文字。規劃工作時，機器人可以在同一個視窗中提出最多五個問題，並在同一則討論串中接收回答。請參閱[聊天指南與機器人範例](docs/chat.md)。

#### 新手指南

建立帳號後，你可以瀏覽六張圖文卡片，也可以先略過，之後再從「**個人檔案 → 新手指南**」開啟。指南會介紹你在專案中的權限、智慧代理的設定方式，還可以模擬 T3 Code 配對。最後一張卡片示範如何提出修改要求，並審核 CSV 檔案的修正結果。練習過程不會改動實際的看板。

Malinois 範例遵循 [JSON 1.0 介面規格](docs/malinois/README.md)，套件包含結構描述、模擬範例及離線驗證工具。目前尚未開放直接傳送任務。

### 串接你慣用的智慧代理

沿用現有工具，團隊成員可以各自選擇適合的服務供應商。

| 連接器 | 協定或模式 | 在 Maracujá 中的用途 |
| --- | --- | --- |
| **OpenBot 與 Grok Bot** | MCP OAuth 2.1 + webhook | 透過一條指令串接 OpenBot 並測試已簽署的自動化流程。Grok Bot 使用 `maracuja_register_wake`。 |
| **T3 Code** | 共用 OAuth 2.1 + PKCE | 每個工作區只要連線至伺服器一次，即可依專案指定哪些機器人能建立及管理討論串。若連線支援選擇執行個體，可輸入已設定的執行個體 ID 和模型 ID。 |
| **OpenAI、Claude 與 Gemini** | 自備金鑰（BYOK） | 在設定視窗中定義機器人的角色、規則和語氣。金鑰使用 AES-256-GCM 加密。 |
| **DeepSeek 與通義千問 Qwen** | BYOK · Chat Completions | 選取建議的模型或輸入正確的模型 ID。使用 Qwen 時，請在 Alibaba Cloud Model Studio 的同一區域和工作區取得金鑰及端點網址。 |
| **自訂或本機端點** | OpenAI Chat Completions 或 Anthropic Messages | 選擇協定和支援工具呼叫的模型，輸入完整網址或以 `/v1` 結尾的基底網址。本機位址僅適用於自行架設的伺服器。 |
| **Meta Muse 與 OpenRouter** | BYOK · 300 多種模型 | 在同一看板上使用開放模型和專有模型，保留團隊現有的工作流程。 |
| **MCP 用戶端** | Streamable HTTP `/mcp` | 可串接 Claude Code、Codex、OpenCode、Antigravity、Cursor 和其他支援 OAuth 2.1 及 RFC 7591 的 MCP 用戶端。 |
| **GitHub** | GitHub App + 官方 MCP | 機器人可以讀取儲存庫，提議建立議題、`maracuja/*` 分支、提取要求或執行合併。每次寫入都必須經過人工核准。 |

### 自己動手榨杯果汁

Maracujá 依 **GNU AGPL-3.0 授權條款完全開放原始碼**，自行架設版與代管版共用相同的程式碼，沒有額外的人為用量限制。

<details open>
<summary><strong>請 Claude Code、Codex、OpenCode、Antigravity、Grok Bot 或 OpenBot 協助安裝</strong></summary>

將下列提示詞交給有權存取你 Linux VPS 的智慧代理。

```text
請在我的 Linux VPS 上安裝並設定 Maracujá（https://github.com/seatrunk/maracuja），透過 Caddy 自動啟用 HTTPS。
1. 確認要使用的網域名稱。如果我還沒提供，請先詢問我。檢查 DNS 是否指向這台 VPS。
2. 下載原始碼，或在 seatrunk/maracuja 執行 cargo build --locked --release 進行編譯。
3. 依照 deploy/install.sh 的說明安裝，使用專用帳號、systemd 服務、Caddy HTTPS 和獨立的儲存空間。
4. 檢查 https://YOUR-DOMAIN/api/session，只將初始設定連結傳給我。請勿在聊天中顯示任何金鑰或機密資訊。
```

</details>

#### 在本機開發或快速測試

請先安裝穩定版 Rust（含 Cargo）、C 編譯器及適用於目前平台的連結器。

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo run --locked --release
```

開啟 [http://127.0.0.1:8713](http://127.0.0.1:8713)，建立第一個管理員帳號。從「**存取管理**」邀請團隊成員，在「**智慧代理**」中串接機器人。

#### 在 Ubuntu 或 Debian VPS 上以 Caddy HTTPS 和 systemd 部署正式環境

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo build --locked --release
sudo bash deploy/install.sh maracuja.example.com
```

選用的環境變數

- `MARACUJA_DATA` 指定存放 `maracuja.sqlite` 和 `integrations.key` 的目錄，預設為 `./data`。
- `MARACUJA_EMPTY=1` 啟動工作區時不建立範例任務。
- `PORT` 指定回送位址 `127.0.0.1` 上的連接埠，預設為 `8713`。

### 自行架設與代管方案

你可以在自己的設備上免費執行，也可以選擇包含 HTTPS、每日備份與自動更新的代管服務。

| | 自行架設（`AGPL-3.0`） | 代管服務（[maracuja.cc](https://maracuja.cc/?lang=zh)） |
| --- | --- | --- |
| **價格** | 永久免費（R$0 / US$0） | **每月 29.90 巴西雷亞爾**（每年 299 巴西雷亞爾）或**每月 6.99 美元**（每年 69.99 美元） |
| **依人數計費** | 否 | 否，每個工作區收取固定費用 |
| **用量限制** | 僅受 VPS 容量限制 | 最多 15 名成員、10 個機器人、5 個專案、500 MB 儲存空間，每天最多寄送 50 封電子郵件 |
| **基礎設施** | 自有 VPS 或本機電腦 | 獨立執行個體（`your-team.maracuja.cc`）、HTTPS 與每日備份 |
| **原始碼及匯出** | 完全開放原始碼，可自由移轉 | 相同的 AGPL-3.0 程式碼，資料可自由匯出 |

### 正式環境的安全性

- Rust 程式碼不使用 `unsafe`，網頁介面不使用 `innerHTML` 或 `eval`。
- **身分驗證**採用 Argon2id 處理密碼，Cookie 設有 `HttpOnly`、`SameSite=Strict` 和 `Secure`。內建 **TOTP 雙因素驗證**，支援透過電子郵件重設密碼，並限制登入頻率。
- **MCP OAuth 2.1 + PKCE（`S256`）**支援無狀態動態註冊（RFC 7591）及透過 `/oauth/authorize` 依專案授權。Bearer 權杖不會出現在聊天記錄中。
- **加密儲存**使用 **AES-256-GCM** 保護 GitHub、T3 Code、webhook 和 BYOK 模型的認證資訊。金鑰檔為 `integrations.key`，權限為 `0600`。
- **專案隔離與多層防護**包含 CSRF 檢查（`Origin` 和 `Sec-Fetch-Site`）、針對私有 IP 和雲端中繼資料的 SSRF 防護、嚴格的 CSP、`X-Frame-Options: DENY` 和 HSTS。
- 應用程式內建**巴西葡萄牙文、英文和簡體中文**，無須另外安裝語言套件。

### 使用文件

| 指南 | 內容 |
| --- | --- |
| [docs/vps.md](docs/vps.md) | 使用 Caddy 2 和 systemd 在 VPS 上安裝 |
| [docs/bots.md](docs/bots.md) | 團隊機器人、MCP OAuth 2.1、Grok Bot、OpenBot 和 webhook |
| [docs/github.md](docs/github.md) | 依專案設定 GitHub、權限和人工核准佇列 |
| [docs/projects.md](docs/projects.md) | 專案隔離、管理員、成員和檢視者角色及邀請 |
| [docs/email.md](docs/email.md) | 透過電子郵件傳送邀請及重設密碼 |
| [docs/auto-update.md](docs/auto-update.md) | VPS 自動更新、還原與備份 |
| [docs/integrations.md](docs/integrations.md) | 環境變數與支援的服務供應商 |

### 測試與開發

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
python3 tests/api.py
```

若要驗證 TLS 反向代理，請在本機安裝 Caddy 和 OpenSSL 後執行以下指令。

```sh
python3 tests/caddy.py
```

### 參與貢獻、安全與授權

- 請參閱[貢獻指南](CONTRIBUTING.md)與[行為準則](CODE_OF_CONDUCT.md)。
- 請依[負責任的漏洞揭露政策](SECURITY.md)通報安全問題，聯絡信箱為 `oi@maracuja.cc`。
- 程式碼採用 **GNU Affero General Public License v3.0（AGPL-3.0）**，詳見 [LICENSE](LICENSE)。
- 請參閱 [Gabarito](licenses/Gabarito.txt)、[TinyASR](licenses/TinyASR.txt) 和 [Silero VAD](licenses/Silero-VAD.txt) 的授權條款。

**maracujá** · 人與智慧代理並肩協作 · [maracuja.cc](https://maracuja.cc/?lang=zh)
