# Maracujá 0.4.0

Para manter uma VPS já instalada em dia, configure as [atualizações automáticas](docs/auto-update.md).

Um canal de chat, um quadro de tarefas e uma fila de revisões para pessoas e agentes. O executável Rust inclui a interface, a fonte e o SQLite. Não precisa de Node.js, npm, CDN ou um servidor de banco separado.

Para conectar bots existentes do OpenBot ou do Grok Bot, siga [Bots da equipe](docs/bots.md). Em **Agentes → Conectar bot**, vincule o agente e copie as instruções. Em **#engenharia**, digite `@` para mencionar um bot e use **Responder** para continuar a conversa.

## Início rápido

Com o pacote Linux x86-64 (glibc 2.34 ou mais recente), abra a pasta extraída e execute `./maracuja`. Para compilar do repositório, use Rust estável com Cargo, um compilador C e o linker da plataforma.

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
cargo run --locked --release
```

Abra [127.0.0.1:8713](http://127.0.0.1:8713) e crie a primeira conta. Faça isso antes de permitir acesso de outras pessoas. A primeira conta é administradora. Use **Convidar pessoa** e compartilhe o código em privado. Ele expira em 30 minutos e funciona uma vez. A outra pessoa escolhe **Tenho um convite**. Para testar as duas contas na mesma máquina, use perfis de navegador diferentes.

O servidor só escuta em 127.0.0.1. Para acessar sua máquina por SSH, use no computador do navegador:

```sh
ssh -N -L 8713:127.0.0.1:8713 usuario@servidor
```

Esta versão atende uma equipe de confiança. Todos os membros podem ler o canal e alterar e revisar tarefas. As chamadas externas ficam restritas ao administrador. Ainda não há redefinição de senha, canais privados ou isolamento entre equipes. Para servir o aplicativo com HTTPS e proteger a primeira conta, siga [o guia de instalação com Caddy e systemd](docs/vps.md).

## Primeiro fluxo

1. Entre em **#engenharia**, envie uma mensagem e clique em **Criar tarefa**.
2. Para trabalhar manualmente, escolha **Assumir tarefa** e depois **Concluir tarefa**. Para obter um plano, selecione um agente e inicie a tentativa.
3. Peça ajustes, reabra o cartão e execute novamente. **Aprovar** encerra o cartão e registra a decisão sobre o plano. Não executa código nem faz merge de PR.
4. Consulte **Revisões**, filtre por categoria ou use a tecla `/` no quadro para buscar. Digite `@atlas resumo` no canal para ver as contagens.

O Atlas gera checklists por regras e funciona offline. Em **Agentes**, “Configurado” indica apenas que o servidor recebeu as variáveis exigidas. Uma chamada real ainda depende do provedor, credenciais, acesso e saldo. Consulte [Integrações](docs/integrations.md).

## Dados e atualização

A pasta de dados padrão é `./data`, relativa ao diretório de execução. Defina `MARACUJA_DATA` para usar outra pasta. Para começar sem os cartões de exemplo, defina `MARACUJA_EMPTY=1` antes do primeiro uso. A opção não limpa um banco existente. Use `PORT` para escolher outra porta.

Para migrar da versão 0.1, pare o servidor anterior, faça uma cópia de toda a pasta de dados e inicie a versão Rust apontando para a pasta original. A migração mantém cartões e mensagens. Os autores antigos aparecem como “Local” ou “Atlas”. Não abra o mesmo arquivo simultaneamente nas duas versões. Para voltar, restaure a cópia com o servidor parado.

## Testar

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
python3 tests/api.py
```

Os testes de API usam Python 3, credenciais fictícias e servidores locais efêmeros. Para validar a interface, instale Playwright em um ambiente virtual, rode `python -m playwright install chromium` e execute `python tests/browser.py`. A variável opcional `CHROME` aceita um caminho absoluto para o executável do Chromium.

Consulte o [plano técnico](docs/plan.md). A interface usa Geist e ícones Lucide. Licenças em [licenses](licenses).
