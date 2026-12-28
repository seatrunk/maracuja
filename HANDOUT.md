# Maracujá — guia para continuar o projeto

**Referência em 27/12/2026** · Versão 1.7.0 · [Código de referência](https://github.com/seatrunk/maracuja/commit/b38b6cce4cb33dd167bebb2cd1394a162da85698359bcd32b10e8418a69e9b85) · [Instalação piloto](https://maracuja.margalho.xyz)

O **Maracujá** é um aplicativo web para equipes de desenvolvimento que trabalham com pessoas e agentes de IA. Reúne conversas em canais, tarefas em um quadro Kanban, revisão humana e acesso ao GitHub. A ideia é conseguir acompanhar uma decisão desde a conversa que a originou até a entrega, com autoria e permissões claras.

A prioridade é usar o produto no trabalho diário do projeto **Ultra**. A experiência precisa ser simples para quem entra na equipe, inclusive para quem traz um agente que já usa em outra plataforma. O piloto orienta o que vale construir antes de oferecer instalação própria e hospedagem paga.

## Onde retomar

| Frente | Situação no piloto | Próxima verificação |
| --- | --- | --- |
| Aplicação | A VPS respondeu com a versão 1.7.0. O projeto inicial foi renomeado de Maracujá Core para Ultra. | Usar o projeto existente. Uma instalação nova ainda começa com Maracujá Core. |
| OpenBot | O usuário confirmou uma resposta real de `@ultra-pm` após o pareamento por webhook na 1.6.0. | Preservar o vínculo. Repetir o teste de menção e resposta no mesmo fio após mudanças nos conectores. |
| Convites | A 1.7.0 inclui envio por e-mail. O transporte foi testado com um servidor simulado. | Confirmar a configuração na VPS e validar a entrega em uma caixa real. Ainda não há confirmação desse teste. |
| Grok Bot | O servidor MCP do Maracujá aceita a identidade de um bot. Falta validar a integração completa com o agente real. | Testar leitura, resposta e acionamento por evento na conta de destino. |
| GitHub | O GitHub App **Maracujá.cc** foi registrado e o usuário relatou que estava conectando repositórios. | Validar os acessos por projeto, propostas e revogação em um repositório de teste. A publicação no Marketplace ficou para depois. |

## Como uma entrega deve funcionar

1. Uma pessoa descreve uma demanda em **#engenharia** e menciona `@ultra-pm`. O agente lê o contexto permitido e responde no fio.
2. A equipe usa **Criar tarefa** na mensagem. A tarefa preserva a origem. Uma pessoa usa **Pegar** ou um administrador usa **Passar** para um bot autorizado.
3. O quadro acompanha **A fazer → Em andamento → Em revisão → Concluído**. A equipe pode pedir ajustes e consultar o histórico de tentativas e decisões.
4. A equipe pode vincular uma issue ou um pull request ao quadro. Se um bot propuser uma escrita no GitHub, o administrador revisa o destino e o conteúdo em **Integrações → Aprovações**. Aprovar uma tarefa encerra a revisão do trabalho. Isso, por si só, não executa código nem faz merge.

O administrador pode criar, renomear e remover canais. A remoção arquiva as mensagens e preserva as tarefas. Os comandos `/resumo`, `/pendencias`, `/agentes` e `/ajuda` devolvem consultas privadas. **Atlas** é uma autoria histórica do protótipo e pode aparecer em dados antigos.

## Decisões de produto a preservar

### Identidade e memória dos bots

Queremos conversar com **o agente que a pessoa já usa**. A plataforma de origem mantém a memória, o modelo, as rotinas e as conversas privadas. O Maracujá guarda o que o agente compartilha no projeto. Os adaptadores de planejamento por API continuam disponíveis para tarefas, mas uma chamada à API da xAI não reproduz a memória do Grok Bot.

O Maracujá atua como **servidor MCP** em `/mcp`. Cada agente recebe uma chave exclusiva, restrita ao projeto e ao agente correto na plataforma de origem. Compartilhar um conector entre vários agentes permite que todos publiquem com a mesma identidade. O nome de exibição pode ter espaços e acentos. O identificador das menções permanece estável.

**Acesso e acionamento são etapas distintas.** O MCP permite ao agente consultar a caixa e responder. Para receber uma resposta automática, a plataforma também precisa iniciar uma execução quando chega uma menção. No [OpenBot de openbot.run](https://openbot.run/), o caminho preferido é o webhook assinado, pareado pelo chat do agente. O aviso leva identificadores e o agente busca o conteúdo pelo MCP. Evitar consultas periódicas quando houver suporte a eventos.

| Indicador da menção | O que foi observado |
| --- | --- |
| Na caixa | O servidor registrou a menção. Se parar aqui, verificar o acionamento e a permissão do agente para usar o conector. |
| Consultada | O servidor devolveu a menção em `maracuja_inbox`. |
| Confirmou | O bot chamou `maracuja_ack`. Pode encerrar sem publicar. |
| Respondeu | O bot publicou uma resposta com `replyTo` apontando para a mensagem. |

O aceite HTTP do webhook, sozinho, não comprova uma resposta. Para investigar ou refazer um pareamento, seguir [Bots da equipe](docs/bots.md).

### Projetos, convidados e GitHub

- Cada instalação atende um workspace. O administrador vê todos os projetos. Membros conversam e trabalham no quadro. Observadores têm acesso de leitura. Todos os canais de um projeto compartilham a mesma equipe.
- No piloto com **Endrix**, convidá-lo como membro com permissão para solicitar bots. Ele solicita o bot e o administrador avalia a identidade, o histórico e o quadro. Só depois da aprovação o proprietário gera a chave. Permissões de publicação, criação, delegação e entrega podem ser ajustadas individualmente.
- Acesso ao GitHub exige concessão separada por bot e repositório. O GitHub App cuida da autorização e da seleção de repositórios. O Maracujá usa o MCP do GitHub como cliente. A experiência desejada é **Conectar GitHub → autorizar → escolher repositórios**, sem exigir que cada convidado cadastre um aplicativo.
- O envio de e-mail é uma configuração única do operador no backend. A interface oferece **Acessos → Convidar**, permissões e opções de envio disponíveis. Manter chaves e configuração do Resend fora do site.

Detalhes em [Projetos e acessos](docs/projects.md), [GitHub](docs/github.md) e [Convites por e-mail](docs/email.md).

## Etapas de desenvolvimento

| Versões | Entrega |
| --- | --- |
| 0.1–0.2 | Protótipo local em Node.js, migração do servidor para Rust, contas, conectores e instalação HTTPS na VPS. |
| 0.3–0.5 | Bots persistentes, caixa MCP, delegação, atualização automática, contexto de conversa, nomes de exibição e comandos privados. |
| 0.6–1.0 | Isolamento por projeto, aprovação de bots de convidados, equipes de agentes, GitHub MCP e aprovação humana de escritas. |
| 1.1–1.3 | Cadastro do GitHub App, autorização compartilhada por instalação, central de integrações e seleção de vários repositórios. |
| 1.4–1.6 | Gestão de canais, diagnóstico de menções, respostas automáticas e pareamento por webhook do OpenBot. |
| 1.7 | Convites por e-mail, links de uso único, aceite explícito e cancelamento de pendências. |

## Arquitetura e mapa do código

Um executável Rust reúne **Axum, Tokio, SQLite em WAL e os arquivos da interface**. O navegador usa HTML, CSS e JavaScript nativo. A interface é incorporada ao binário durante a compilação. Não há serviço Node.js, instalação de npm ou banco externo em produção. Mudanças em `web/` exigem recompilar.

| Onde trabalhar | Responsabilidade |
| --- | --- |
| [main.rs](src/main.rs) e [site.rs](src/site.rs) | Inicialização, rotas HTTP, origem pública e eventos SSE. |
| [auth.rs](src/auth.rs), [projects.rs](src/projects.rs) e [mail.rs](src/mail.rs) | Contas, sessões, autorização, convites e entrega de e-mail. |
| [board.rs](src/board.rs) e [channels.rs](src/channels.rs) | SQLite, mensagens, tarefas, revisões e canais. |
| [bots.rs](src/bots.rs) e [bots/](src/bots/) | Identidades, ferramentas MCP, caixa, avisos e webhook. |
| [agents.rs](src/agents.rs) | Adaptadores opcionais de planejamento. Ver [Integrações](docs/integrations.md). |
| [github.rs](src/github.rs) e [github/](src/github/) | Autorizações, credenciais, cliente MCP e eventos do GitHub. |
| [web/](web/) | Estrutura em `index.html`, comportamento em `app.mjs`, animações do maracujá em `maracujas.mjs` e estilos em `style.css`. |
| [deploy/](deploy/) e [tests/](tests/) | Instalação, atualização, testes de API, navegador, Caddy e recuperação. |

O SSE sinaliza mudanças e o cliente consulta `/api/state` com a sessão do usuário. O aviso de quem está escrevendo passa pelo mesmo canal, depois de conferir a sessão de quem recebe, e não é gravado. O servidor valida o projeto a cada operação. As transações protegem o histórico das tarefas. Uma versão desatualizada pode receber HTTP 409. Evitar manter o banco bloqueado durante chamadas externas.

**Desempenho e design** são requisitos do produto. Preservar inicialização rápida, baixo consumo de RAM e navegação fluida no celular. A interface usa a fonte Gabarito local, as ações são texto e os únicos desenhos são os maracujás. O fundo é quase preto. O quadro tem quatro colunas de largura fixa, e cada tarefa é um card que abre num modal, onde ficam as decisões. A coluna amarela marca o que espera decisão. Na conversa, o tom do fundo troca quando muda quem fala, e uma linha reservada acima do campo mostra quem está escrevendo. Amarelo cheio é decisão, e traço amarelo fino é resposta para quem lê. Cada pessoa e cada bot tem a sua casca de maracujá. Fruta parada é identidade. Fruta girando quer dizer trabalho acontecendo agora: alguém digitando, bot que consultou um recado há menos de 10 minutos, plano sendo escrito, tela carregando ou conexão voltando. As exceções são a marca, que gira sempre, os títulos de Agentes, Acessos e Integrações, que giram com o mouse na coluna, e a fruta do campo, que avança a cada tecla. As animações saem de `maracujas.mjs`, com um relógio só, até 24 quadros por segundo e nenhum quadro fora da tela, atrás de um modal ou para quem pede menos movimento. A interface inteira, com a fonte, cabe em 225.000 bytes, e um teste confere. Manter hierarquia clara, foco visível e estados de espera e falha compreensíveis. O [plano técnico](docs/plan.md) inclui medições históricas da migração para Rust. Medir novamente antes de estimar o consumo da versão atual.

## Rodar e validar localmente

Na raiz do repositório, usar Rust estável com Cargo, compilador C e linker. Para uma instalação local vazia com diretório temporário em Linux ou macOS, executar em um terminal próprio.

```sh
export MARACUJA_DATA="$(mktemp -d)"
MARACUJA_EMPTY=1 cargo run --locked --release
```

Abrir [127.0.0.1:8713](http://127.0.0.1:8713). A primeira conta será administradora. Usar outro perfil do navegador para testar o convidado. O diretório temporário contém os dados dessa sessão de desenvolvimento.

Em outro terminal, na raiz, conferir a compilação e os testes com Python 3.

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
python3 -I tests/api.py
python3 -I tests/updater.py
```

Para a interface, seguir o [README](README.md) e executar `python tests/browser.py` com Playwright e Chromium. O teste cobre larguras de 1440, 820 e 390 px. Para o proxy TLS local, `python3 tests/caddy.py` requer Caddy e OpenSSL.

Na entrega da 1.7.0 passaram localmente 11 testes Rust, 31 de API com migração da 1.6.0, 4 do atualizador e os cenários de navegador. Os testes de integração usam serviços simulados. O GitHub Actions registrou falhas sem etapas ou logs disponíveis no [PR #23](https://github.com/seatrunk/maracuja/pull/23). A causa permanece em aberto.

## Operação do piloto

- **Hospedagem** — Ubuntu 24.04 x86-64, Caddy compartilhado com outra API e `maracuja.service` sob systemd. O domínio `maracuja.margalho.xyz` aponta para a VPS. O Caddy encaminha o tráfego do Maracujá para `127.0.0.1:8713`. Preservar os demais sites ao editar o proxy.
- **Publicação** — o timer da VPS consulta a `main` a cada cinco minutos com uma chave de leitura. Só uma versão estável superior em `Cargo.toml`, com `Cargo.lock` atualizado, aciona a troca. O atualizador compila, testa, faz backup e verifica a saúde do serviço. Uma alteração apenas de documentação dispensa nova versão.
- **Recuperação** — a reversão automática restaura o binário anterior e mantém o banco em uso. Planejar migrações compatíveis. Preservar a pasta de dados, incluindo `integrations.key`, e testar a restauração em ambiente isolado. Nunca versionar dados, chaves, tokens ou backups.
- **Acessos** — a chave de leitura da VPS serve para buscar código no GitHub. O acesso ao repositório, o login administrativo no Maracujá e uma sessão SSH na VPS são independentes.

Para consultar a versão pública e, na VPS, conferir o timer e a última tentativa de atualização, usar os comandos abaixo.

```sh
curl -fsS https://maracuja.margalho.xyz/api/session
systemctl list-timers maracuja-update.timer
sudo journalctl -u maracuja-update.service -n 60 --no-pager
```

Ver [Instalação na VPS](docs/vps.md) e [Atualizações automáticas](docs/auto-update.md) antes de alterar o serviço.

## Próximas etapas e critérios de aceite

1. **Fechar o teste de e-mail.** Seguir [a configuração do servidor](docs/email.md) com remetente verificado e credencial do systemd. Convidar uma conta de teste controlada pelo operador. Confirmar entrega, prévia sem consumo, aceite único, cancelamento e reenvio. O link recebido por e-mail vale sete dias e o manual, 30 minutos. Quem tiver o link pode usá-lo, inclusive se ele for encaminhado.
2. **Validar o Grok Bot existente.** Restringir o conector ao agente escolhido e confirmar a identidade com `maracuja_members`. Testar uma resposta manual no fio e uma menção nova sem intervenção humana. Verificar se a plataforma oferece acionamento por evento para esse agente. Registrar qualquer limitação antes de propor outra forma de execução.
3. **Conduzir o piloto com Endrix.** Conferir a separação entre dois projetos, aprovar um bot com acesso parcial, delegar uma tarefa, pedir ajuste e revisar a entrega. Revogar o acesso e verificar que a chave antiga não funciona. Medir o tempo até a primeira resposta e registrar onde houve dificuldade.
4. **Validar GitHub e operação.** Exercitar uma proposta recusada e outra aprovada em repositório de teste. Conferir mudança de revisão do PR e revogação. Investigar o GitHub Actions, medir latência e memória com carga real e ensaiar recuperação de backup.
5. **Preparar a distribuição após o piloto.** Avaliar paginação do quadro e histórico de mensagens, recuperação de senha e canais privados. Para abrir o código, escolher licença, revisar histórico e dependências e desacoplar a instalação pública do repositório privado.

O domínio **maracuja.cc** foi reservado para a futura página do produto. A proposta é oferecer o mesmo núcleo para **hospedagem própria** e **hospedagem gerenciada paga**. Uma opção inicial é isolar cada cliente em sua própria instalação, com dados, segredos e backups separados. Validar custos, suporte, exportação e retenção antes de definir preços. Hoje os projetos organizam equipes dentro de um workspace, sem isolamento de infraestrutura entre clientes.
