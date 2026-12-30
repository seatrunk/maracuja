# GitHub no Maracujá 1.3

A página **Integrações** reúne GitHub, OpenBot e Grok Bot. O administrador controla os vínculos por projeto. A atualização mantém os repositórios e os acessos existentes. Ela não cadastra aplicativos no GitHub.

## Conectar e escolher repositórios

1. Selecione o projeto e abra **Integrações → Conectar GitHub**. No GitHub, escolha a conta ou a organização, permita apenas os repositórios necessários e autorize. Se o app já estiver instalado, use **Já instalei** para iniciar a autorização diretamente. A organização pode exigir aprovação.
2. De volta ao Maracujá, selecione até 50 repositórios por vez. É possível marcar itens em páginas diferentes e alternar entre contas de instalação. O filtro atua na página visível. A seleção vale por dez minutos na sessão e no projeto de origem.
3. Confira a quantidade e clique em **Conectar**. O Maracujá verifica a seleção novamente e consulta os pull requests pelo MCP. Se algum acesso falhar, nenhum item do lote será adicionado. Confira as permissões e atualize a lista.
4. Para outro projeto, abra **Integrações → Escolher repositórios**. A autorização da conta é reutilizada. Os repositórios e as permissões dos bots precisam ser escolhidos em cada projeto.

A lista inclui os repositórios [acessíveis à conta e à instalação](https://docs.github.com/en/rest/apps/installations). A página pode mostrar um botão para preparar o servidor se o operador ainda não tiver feito o cadastro inicial.

## Gerenciar e remover acessos

- Para remover apenas um vínculo, abra o repositório em **Integrações** e use **Desconectar repositório**.
- Em **Gerenciar conta**, ajuste os repositórios liberados no GitHub ou renove a autorização com a mesma conta. Para trocar de usuário do GitHub, desconecte o anterior primeiro.
- **Desconectar conta** remove a credencial local e todos os vínculos que dependem dela, incluindo permissões de bots e pedidos pendentes em todos os projetos. A confirmação informa a quantidade afetada. As tarefas e as conexões independentes são mantidas.
- Para [revogar no GitHub](https://docs.github.com/en/apps/using-github-apps/reviewing-and-revoking-authorization-of-github-apps), abra **Gerenciar conta → Revogar autorização no GitHub** e confirme na conta que autorizou o aplicativo. Isso é independente da remoção local.

## Cadastro único pelo operador

1. Confira a origem pública HTTPS. O GitHub exibirá esse endereço na página do app e usará a raiz com barra final para os retornos (por exemplo, `https://maracuja.example.com/`).
2. Abra **Integrações → Preparar GitHub** ou **Opções do servidor → Configurar app compartilhado**. Informe o usuário ou organização que administrará o cadastro. Marque a opção de organização somente se for o caso.
3. O app começa com leitura de código, issues, pull requests e Actions. Solicite escrita apenas se quiser executar ações aprovadas. As permissões solicitadas se aplicam a todas as instalações desse app. O webhook do aplicativo fica inativo.
4. Revise o domínio e a visibilidade pública do app. Outras contas poderão instalá-lo. A visibilidade dos repositórios permanece igual. Clique em **Revisar no GitHub**. Se o nome sugerido `Maracuja` estiver indisponível, ajuste-o no GitHub. Confirme o cadastro e aguarde o retorno.
5. Use **Conectar GitHub** para instalar e autorizar a conta. O cadastro novo solicita autorização durante a instalação. Se o app foi criado na 1.2, habilite **Request user authorization (OAuth) during installation** nas configurações do GitHub ou use **Já instalei** depois de instalar.

Há um cadastro compartilhado por servidor e uma credencial cifrada por administrador conectado. A renovação é centralizada. A criação e a renovação de vínculos não copiam a credencial entre projetos. Conexões criadas na versão 1.2 continuam independentes. Se o domínio mudar, atualize os endereços do aplicativo no GitHub antes de alterar a origem do servidor. Preserve o banco de dados e a chave das integrações.

## Self-hosting com app privado

1. Entre como administrador, selecione o projeto e abra **Integrações → Opções do servidor → Conectar repositório**. Informe o proprietário e o repositório, por exemplo `seatrunk/maracuja`.
2. Se for uma organização, marque **O repositório pertence a uma organização**. Para uma conta pessoal, entre no GitHub como o dono da conta e deixe essa opção desmarcada. Comece com leitura de código, issues, pull requests e Actions. Se precisar executar alterações aprovadas, solicite também escrita ao cadastrar o aplicativo.
3. Clique em **Continuar no GitHub**. Confira o nome e confirme a criação do [GitHub App privado](https://docs.github.com/en/apps/sharing-github-apps/registering-a-github-app-from-a-manifest). A organização pode exigir um administrador. O navegador volta ao Maracujá. Essa etapa só acontece uma vez por proprietário nesta instalação.
4. Abra **Instalar ou escolher repositórios** em outra aba e selecione apenas os repositórios que pretende conectar. Volte à aba original e clique em **Autorizar pelo GitHub**. O Maracujá valida a conexão listando os PRs abertos pelo [MCP oficial](https://github.com/github/github-mcp-server). A lista pode estar vazia. Para cada novo repositório do mesmo proprietário, confira se a instalação o inclui e autorize a conexão.
5. Clique no repositório para abrir a folha e use as abas para consultar o repositório. As listas pedem até 15 entradas por vez. A leitura de arquivos exibe até 32 mil caracteres. Clique em **Vincular tarefa** para importar uma issue ou um PR aberto. O título e o link ficarão visíveis à equipe do projeto. Cada vínculo importa uma vez.

O cadastro do aplicativo valida o formato de `proprietário/repositório`. A verificação de acesso ocorre depois da autorização, inclusive para repositórios privados. Se aparecer **Repositório não encontrado ou sem acesso**, confira a grafia, o acesso da sua conta, os repositórios selecionados na instalação e a permissão de leitura de pull requests. O Maracujá só salva a conexão depois que a consulta funciona.

A conexão do ChatGPT e a chave SSH do atualizador são independentes. O Maracujá usa `https://api.githubcopilot.com/mcp/`. A variável de servidor `GITHUB_MCP_URL` substitui o destino de **todas** as credenciais MCP. Só use um servidor de confiança. Confira a URL pública HTTPS do serviço antes do cadastro. O endereço de retorno é a raiz dessa URL, com a barra final.

## Credenciais e alternativas

O navegador deve concluir cada retorno na aba original em até dez minutos. O estado é descartável e vinculado à sessão e ao projeto. Na autorização direta, o Maracujá usa PKCE. No retorno integrado à instalação, o próprio GitHub inicia a autorização. O servidor descarta a chave privada e o segredo de webhook gerados pelo cadastro. Ele guarda o segredo OAuth, as credenciais de acesso e os segredos de webhook configurados à parte com AES-256-GCM. Se o GitHub enviar uma credencial de renovação, o Maracujá renova o acesso sob demanda.

Para usar um [token granular](https://github.com/settings/personal-access-tokens/new), expanda **Usar token manualmente**. Selecione apenas o repositório desejado e um prazo de expiração no GitHub. Comece com **Pull requests → Read-only** e acrescente as permissões necessárias. Cole o token no campo protegido e clique em **Testar e conectar**. Esse caminho também usa o MCP.

Instalações com `GITHUB_CLIENT_ID` e `GITHUB_CLIENT_SECRET` definidos usam a [OAuth App](https://github.com/settings/developers) configurada pelo operador em vez do cadastro guiado. Esse caminho solicita o escopo amplo `repo`. O adaptador antigo de leitura configurado por `GITHUB_REPO` e `GITHUB_MCP_TOKEN` continua disponível ao administrador no projeto inicial.

Para trocar uma credencial, desconecte o repositório e conecte outra vez. Desconectar remove vínculos, pedidos e permissões locais daquele repositório e mantém as tarefas e o cadastro do aplicativo. Remova também o webhook e revogue o token ou a autorização no GitHub se quiser encerrar o acesso. Revogar uma autorização pode afetar outros repositórios do mesmo aplicativo.

A chave fica em `integrations.key`, na pasta de dados, com modo 0600 ao criar em Unix. Um backup da pasta contém os dados e a chave. Proteja-o como segredo e restaure os dois juntos. A perda da chave impede decifrar os segredos. As propostas de alteração podem conter código e ficam no banco do projeto. Não envie segredos em pedidos.

## Permissões e aprovação

Somente o administrador usa a página Integrações. Cada bot começa sem acesso. Abra o repositório em **Integrações** e, em **Acesso dos bots**, clique em **Mudar** ao lado de um bot do mesmo projeto. O proprietário de um bot pode operar sua credencial. Considere o acesso como compartilhado com essa pessoa e com a plataforma externa.

- **Leitura** libera listas de PRs, issues, branches, commits, Actions e releases. Os títulos podem conter informação interna.
- **Código** libera a leitura de arquivos.
- **Propostas** permite pedir criação de issue e comentário. Com código habilitado, permite também propor branch, gravação de arquivo, abertura de PR e merge. O servidor limita branches de escrita ao prefixo `maracuja/` e bloqueia gravações em `.github/`.
- Atualize as ferramentas do cliente MCP após mudar permissões. `maracuja_github` consulta e `maracuja_github_request` solicita aprovação. A última exige um `requestId` único por ação. Alterar a permissão cancela pedidos pendentes do agente nesse repositório. Revogar o agente remove seus acessos.

Em **Integrações → Aprovações**, confira autor, destino e conteúdo. Para um merge, revise as alterações e os testes no GitHub. O merge é squash. Uma revisão diferente, um PR em rascunho ou um servidor sem suporte a `expectedHeadSha` interrompe a execução. O app não impõe CI verde. Configure proteção de branch no próprio GitHub.

A autorização humana inicia uma tentativa. Uma revogação posterior não desfaz chamadas já autorizadas e em trânsito. Se o estado for **Verificar**, confira o GitHub antes de encerrar. Uma indisponibilidade ou reinicialização não gera repetição automática. O acesso administrativo registra pedidos e decisões em **Acessos**.

## Automação opcional

Na folha do repositório, em **Quadro automático**, clique em **Configurar webhook** e copie a URL e o segredo de uso único. No repositório, abra **Settings → Webhooks**, configure JSON, mantenha HTTPS com validação do certificado e selecione **Issues** e **Pull requests**. Para comparar testes, inclua **Workflow jobs**. O Maracujá aceita até 1 MiB por evento e valida a assinatura SHA-256 sobre o corpo recebido. Um evento de issue encerrada como concluída ou PR integrado envia uma tarefa já vinculada em A fazer ou Em andamento para revisão. A equipe decide a conclusão. Entregas repetidas não criam revisões duplicadas.

### Testes na revisão

Importe o PR no quadro e configure o webhook antes das execuções que pretende comparar. Ao entregar com `maracuja_submit`, o bot pode informar `sha` (40 ou 64 dígitos hexadecimais) e `test` (título exato de uma etapa do workflow). Use um título exclusivo e um teste por etapa. O texto de uma proposta sem esses campos continua válido como relato.

A revisão usa os [eventos de jobs](https://docs.github.com/en/webhooks/webhook-events-and-payloads#workflow_job) assinados deste repositório. A faixa mostra a origem, o link, o SHA e o resultado da etapa concluída. A comparação exige o mesmo workflow, job e título na versão anterior conhecida. O resultado de uma etapa não garante a aprovação do workflow inteiro. Etapas puladas, nomes duplicados, execuções sem etapas e commits de merge com SHA diferente ficam sem confirmação.

Uma nova tentativa do job substitui o resultado anterior. Quando o webhook informa que o PR mudou, peça uma nova entrega com a versão atual. Acompanhe também o recebimento dos eventos no GitHub. Se faltar uma entrega do webhook, a tela pode estar desatualizada. Aprovar no quadro conclui a revisão interna. Escritas no GitHub têm aprovação separada.

## Validação

A suíte local usa um servidor MCP de teste, sem credenciais reais. Exercita chamadas de leitura, propostas, rejeição, aprovação, SHA alterado, eventos assinados e troca de permissões. Após conectar um repositório real, confirme PRs e issues antes de habilitar qualquer escrita.
