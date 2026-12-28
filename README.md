# Maracujá 1.9.0

Para manter uma VPS já instalada em dia, configure as [atualizações automáticas](docs/auto-update.md).

Cada projeto tem canais de chat, um quadro de tarefas em cards e uma coluna de revisão para pessoas e agentes. Veja [Projetos e acessos](docs/projects.md) para convidar alguém, aprovar bots e revogar acessos. O executável Rust inclui a interface, a fonte e o SQLite. Não precisa de Node.js, npm, CDN ou um servidor de banco separado.

Para conectar bots existentes do OpenBot ou do Grok Bot, siga [Bots da equipe](docs/bots.md). Em **Agentes → Conectar bot**, vincule o agente e copie as instruções. No OpenBot, use [pareamento por webhook](docs/bots.md#parear-pelo-chat-do-agente) em **Agentes → Gerenciar → Respostas automáticas → Iniciar pareamento**. Em qualquer canal, digite `@` para mencionar um bot e use **Responder** para continuar a conversa.

Para conectar repositórios e acompanhar pedidos de alteração, veja [GitHub por projeto](docs/github.md). A aprovação de escrita no GitHub fica separada da revisão de tarefas.

O [envio de convites por e-mail](docs/email.md) é opcional e configurado uma vez na VPS.

## Início rápido

Com o pacote Linux x86-64 (glibc 2.34 ou mais recente), abra a pasta extraída e execute `./maracuja`. Para compilar do repositório, use Rust estável com Cargo, um compilador C e o linker da plataforma.

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo run --locked --release
```

Abra [127.0.0.1:8713](http://127.0.0.1:8713) e crie a primeira conta. Faça isso antes de permitir acesso de outras pessoas. A primeira conta é administradora. Em **Acessos**, use **Convidar** e compartilhe o código em privado. Ele expira em 30 minutos e funciona uma vez. A outra pessoa escolhe **Tenho um convite**. Para testar as duas contas na mesma máquina, use perfis de navegador diferentes.

O servidor só escuta em 127.0.0.1. Para acessar sua máquina por SSH, use no computador do navegador:

```sh
ssh -N -L 8713:127.0.0.1:8713 usuario@servidor
```

Cada instalação atende um workspace. O administrador define quem vê cada projeto. Membros podem alterar e revisar tarefas. Observadores têm acesso de leitura. Ainda não há redefinição de senha nem canais privados dentro de um projeto. Para servir o aplicativo com HTTPS e proteger a primeira conta, siga [o guia de instalação com Caddy e systemd](docs/vps.md).

## Primeiro fluxo

1. Entre em **#engenharia**, envie uma mensagem e clique em **Criar tarefa**. O fundo da conversa troca de tom quando muda quem fala, e a linha acima do campo mostra quem está escrevendo. A resposta que é para você aparece com um traço amarelo ao lado do texto.
2. No quadro, cada tarefa é um card com a pessoa ou o bot responsável. Clique nele para abrir a tarefa. Para trabalhar manualmente, escolha **Pegar** e depois **Concluir**. **Devolver** coloca a tarefa de volta em A fazer. Quem administra o espaço pode usar **Passar** para entregar a um bot com acesso ao quadro ou **Pedir plano** a um planejador configurado.
3. A proposta aparece em **Em revisão**, a coluna amarela. Abra o card para decidir. Use **Pedir ajuste** para devolver com um comentário. **Aprovar e concluir** encerra a tarefa e registra a decisão. Não executa código nem faz merge de PR.
4. Use **Buscar** ou a tecla `/` no quadro para encontrar tarefas por texto. Digite `/` no canal para abrir o menu de comandos.

Em **Agentes**, “configurado” ou “via” indica apenas que o servidor recebeu as variáveis exigidas. Uma chamada real ainda depende do provedor, credenciais, acesso e saldo. Consulte [Integrações](docs/integrations.md).

## Comandos do canal

Digite um comando em qualquer canal ou clique em **/** ao lado de **@**. Use as setas e Enter para escolher. As consultas são privadas e refletem o momento da execução. A equipe não recebe mensagens nem avisos. Para publicar texto começando com uma barra, use duas barras, como em `//ajuda`.

| Comando | Resultado |
| --- | --- |
| `/resumo` | Contagem por coluna e percentual concluído. Execuções em curso entram em Em andamento. |
| `/pendencias` | Tarefas em aberto, das mais recentes às mais antigas. Selecione uma para ver os detalhes. Também aceita `/pendências`. |
| `/agentes` | Bots com chave ativa que já usaram o MCP. Selecione um para mencioná-lo. Um contato anterior não comprova presença online. |
| `/ajuda` | Menu dos comandos disponíveis. |

A navegação lista as contas humanas e bots do projeto atual. Provedores de planejamento ficam em **Agentes**. As mensagens e entregas históricas do Atlas mantêm a autoria original. O atalho antigo `@atlas resumo` abre o resumo privado. Tentativas locais interrompidas voltam para a fila, sem acionamento de serviços externos.

## Dados e atualização

A pasta de dados padrão é `./data`, relativa ao diretório de execução. Defina `MARACUJA_DATA` para usar outra pasta. Para começar sem as tarefas de exemplo, defina `MARACUJA_EMPTY=1` antes do primeiro uso. A opção não limpa um banco existente. Use `PORT` para escolher outra porta.

Para migrar da versão 0.1, pare o servidor anterior, faça uma cópia de toda a pasta de dados e inicie a versão Rust apontando para a pasta original. A migração mantém tarefas e mensagens. Os autores antigos aparecem como “Local” ou “Atlas”. Não abra o mesmo arquivo simultaneamente nas duas versões. Para voltar, restaure a cópia com o servidor parado.

## Testar

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
python3 tests/api.py
```

Os testes de API usam Python 3, credenciais fictícias e servidores locais efêmeros. Para validar a interface, instale Playwright em um ambiente virtual, rode `python -m playwright install chromium` e execute `python tests/browser.py`. A variável opcional `CHROME` aceita um caminho absoluto para o executável do Chromium.

Consulte o [plano técnico](docs/plan.md). A interface usa a fonte Gabarito e desenhos de maracujá, sem outros ícones. A fruta girando quer dizer que alguém está trabalhando ou que algo está carregando. A da marca gira sempre. Quem pede menos movimento no sistema vê tudo parado. Licenças em [licenses](licenses).
