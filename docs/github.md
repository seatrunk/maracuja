# GitHub no Maracujá 1.2

A página **GitHub** é exclusiva do administrador. A instalação pode usar um app compartilhado para várias contas, apps privados por proprietário ou tokens granulares. Atualizar o Maracujá mantém as conexões anteriores e não cadastra nada no GitHub.

## Piloto com um GitHub App compartilhado

### Cadastro pelo operador

1. Confira o endereço público HTTPS do servidor. O GitHub exibirá esse endereço na página do app e usará a raiz com barra final para os retornos. No piloto o endereço é `https://maracuja.margalho.xyz/`.
2. Abra **GitHub → Configurar app compartilhado**. Informe o usuário ou a organização que será dono do cadastro. Marque a opção de organização somente se for o caso. Use uma conta que possa registrar o aplicativo.
3. A configuração inicial pede leitura de código, issues, pull requests e Actions. Se o serviço for executar alterações aprovadas, solicite escrita em código, issues e pull requests. Essa escolha vale para todas as instalações do app. O webhook do aplicativo fica inativo.
4. Confira o endereço, confirme a visibilidade pública do app e clique em **Revisar no GitHub**. Confira o nome sugerido, `Maracuja`. Se estiver indisponível, edite-o no GitHub. Só confirme se o proprietário e as permissões estiverem corretos. Volte na mesma aba.
5. O cadastro fica vinculado a este servidor. O administrador verá o nome e o proprietário no painel de todos os projetos. O GitHub permite que outras contas instalem um app público. A visibilidade dos repositórios, a entrada de pessoas no Maracujá e os acessos de bots continuam independentes.

A instalação compartilhada permite **um cadastro por banco de dados**. Não há substituição pela interface. Se o domínio mudar, atualize a página e os retornos do aplicativo no GitHub antes de mudar a origem do servidor. Preserve o banco e a chave de integrações. A instalação de outro servidor self-hosted não usa o cadastro deste servidor.

### Conectar um repositório ao projeto

1. Selecione o projeto e clique em **GitHub → Conectar repositório**. No primeiro acesso, abra **Instalar ou ajustar acesso**. No GitHub, escolha a conta ou organização e libere só os repositórios desejados. Aguarde a aprovação da organização, se necessária.
2. Volte ao Maracujá e clique em **Autorizar e escolher repositório**. Autorize com uma conta que também tenha acesso aos repositórios. O navegador volta ao projeto original.
3. Escolha a conta, se houver várias, e clique no repositório. A lista usa os [acessos concedidos ao aplicativo e à pessoa](https://docs.github.com/en/rest/apps/installations). Se o repositório não aparecer, ajuste a instalação e atualize a lista.
4. O servidor confere novamente a seleção com o GitHub e testa a leitura de pull requests pelo MCP antes de salvar. Repita a autorização para conectar outro repositório. Cada bot começa sem acesso. Para liberar um bot específico, abra **Configurar** no repositório.

A seleção temporária dura dez minutos, pertence à sessão e ao projeto e é consumida ao concluir uma conexão. O navegador recebe uma referência temporária. O servidor usa a API de instalações do GitHub para listar contas e repositórios, e o MCP para consultar e operar o repositório. O fluxo compartilhado usa OAuth com PKCE e as permissões do GitHub App, sem solicitar o escopo geral `repo`.

## Self-hosting com app privado

Se já houver um app compartilhado, selecione **Usar app privado ou token** no diálogo de conexão para acessar as alternativas.

1. Entre como administrador, selecione o projeto e abra **GitHub → Conectar repositório**. Informe o proprietário e o repositório, por exemplo `seatrunk/maracuja`.
2. Se for uma organização, marque **O repositório pertence a uma organização**. Para uma conta pessoal, entre no GitHub como o dono da conta e deixe essa opção desmarcada. Comece com leitura de código, issues, pull requests e Actions. Se precisar executar alterações aprovadas, solicite também escrita ao cadastrar o aplicativo.
3. Clique em **Continuar no GitHub**. Confira o nome e confirme a criação do [GitHub App privado](https://docs.github.com/en/apps/sharing-github-apps/registering-a-github-app-from-a-manifest). A organização pode exigir um administrador. O navegador volta ao Maracujá. Essa etapa só acontece uma vez por proprietário nesta instalação.
4. Abra **Instalar ou escolher repositórios** em outra aba e selecione apenas os repositórios que pretende conectar. Volte à aba original e clique em **Autorizar pelo GitHub**. O Maracujá valida a conexão listando os PRs abertos pelo [MCP oficial](https://github.com/github/github-mcp-server). A lista pode estar vazia. Para cada novo repositório do mesmo proprietário, confira se a instalação o inclui e autorize a conexão.
5. Use as abas para consultar o repositório. As listas pedem até 15 entradas por vez. A leitura de arquivos exibe até 32 mil caracteres. Clique em **Vincular cartão** para importar uma issue ou um PR aberto. O título e o link ficarão visíveis à equipe do projeto. Cada vínculo importa uma vez.

O cadastro do aplicativo valida o formato de `proprietário/repositório`. A verificação de acesso ocorre depois da autorização, inclusive para repositórios privados. Se aparecer **Repositório não encontrado ou sem acesso**, confira a grafia, o acesso da sua conta, os repositórios selecionados na instalação e a permissão de leitura de pull requests. O Maracujá só salva a conexão depois que a consulta funciona.

A conexão do ChatGPT e a chave SSH do atualizador são independentes. O Maracujá usa `https://api.githubcopilot.com/mcp/`. A variável de servidor `GITHUB_MCP_URL` substitui o destino de **todas** as credenciais MCP. Só use um servidor de confiança. Confira a URL pública HTTPS do serviço antes do cadastro. O endereço de retorno é a raiz dessa URL, com a barra final.

## Credenciais e alternativas

O navegador deve concluir cada retorno na aba original em até dez minutos. O estado é descartável e vinculado à sessão e ao projeto. A autorização usa PKCE. O servidor descarta a chave privada e o segredo de webhook gerados pelo cadastro. Ele guarda o segredo OAuth, as credenciais de acesso e os segredos de webhook configurados à parte com AES-256-GCM. Se o GitHub enviar uma credencial de renovação, o Maracujá renova o acesso sob demanda.

Para usar um [token granular](https://github.com/settings/personal-access-tokens/new), expanda **Usar token manualmente**. Selecione apenas o repositório desejado e um prazo de expiração no GitHub. Comece com **Pull requests → Read-only** e acrescente as permissões necessárias. Cole o token no campo protegido e clique em **Testar e conectar**. Esse caminho também usa o MCP.

Instalações com `GITHUB_CLIENT_ID` e `GITHUB_CLIENT_SECRET` definidos usam a [OAuth App](https://github.com/settings/developers) configurada pelo operador em vez do cadastro guiado. Esse caminho solicita o escopo amplo `repo`. O adaptador antigo de leitura configurado por `GITHUB_REPO` e `GITHUB_MCP_TOKEN` continua disponível ao administrador no projeto inicial.

Para trocar uma credencial, desconecte o repositório e conecte outra vez. Desconectar remove vínculos, pedidos e permissões locais daquele repositório e mantém os cartões e o cadastro do aplicativo. Remova também o webhook e revogue o token ou a autorização no GitHub se quiser encerrar o acesso. Revogar uma autorização pode afetar outros repositórios do mesmo aplicativo.

A chave fica em `integrations.key`, na pasta de dados, com modo 0600 ao criar em Unix. Um backup da pasta contém os dados e a chave. Proteja-o como segredo e restaure os dois juntos. A perda da chave impede decifrar os segredos. As propostas de alteração podem conter código e ficam no banco do projeto. Não envie segredos em pedidos.

## Permissões e aprovação

Somente o administrador usa a página GitHub. Cada bot começa sem acesso. Em **GitHub → Configurar**, selecione um bot do mesmo projeto. O proprietário de um bot pode operar sua credencial. Considere o acesso como compartilhado com essa pessoa e com a plataforma externa.

- **Leitura** libera listas de PRs, issues, branches, commits, Actions e releases. Os títulos podem conter informação interna.
- **Código** libera a leitura de arquivos.
- **Propostas** permite pedir criação de issue e comentário. Com código habilitado, permite também propor branch, gravação de arquivo, abertura de PR e merge. O servidor limita branches de escrita ao prefixo `maracuja/` e bloqueia gravações em `.github/`.
- Atualize as ferramentas do cliente MCP após mudar permissões. `maracuja_github` consulta e `maracuja_github_request` solicita aprovação. A última exige um `requestId` único por ação. Alterar a permissão cancela pedidos pendentes do agente nesse repositório. Revogar o agente remove seus acessos.

Em **GitHub → Aprovações**, confira autor, destino e conteúdo. Para um merge, revise as alterações e os testes no GitHub. O merge é squash. Uma revisão diferente, um PR em rascunho ou um servidor sem suporte a `expectedHeadSha` interrompe a execução. O app não impõe CI verde. Configure proteção de branch no próprio GitHub.

A autorização humana inicia uma tentativa. Uma revogação posterior não desfaz chamadas já autorizadas e em trânsito. Se o estado for **Verificar**, confira o GitHub antes de encerrar. Uma indisponibilidade ou reinicialização não gera repetição automática. O acesso administrativo registra pedidos e decisões em **Acessos**.

## Automação opcional

Em **Configurar → Configurar webhook**, copie a URL e o segredo de uso único. No repositório, abra **Settings → Webhooks**, configure JSON, mantenha HTTPS com validação do certificado e selecione apenas Issues e Pull requests. O Maracujá aceita até 1 MiB por evento e valida a assinatura SHA-256 sobre o corpo recebido. Um evento de issue encerrada como concluída ou PR integrado envia um cartão já vinculado em A fazer ou Em andamento para revisão. A equipe decide a conclusão. Entregas repetidas não criam revisões duplicadas.

## Validação

A suíte local usa um servidor MCP de teste, sem credenciais reais. Exercita chamadas de leitura, propostas, rejeição, aprovação, SHA alterado, eventos assinados e troca de permissões. Após conectar um repositório real, confirme PRs e issues antes de habilitar qualquer escrita.
