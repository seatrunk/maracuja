# GitHub no Maracujá 1.0

## Primeiro repositório

1. Selecione o projeto na barra lateral. Como administrador, abra **GitHub → Conectar repositório**.
2. No [GitHub](https://github.com/settings/personal-access-tokens/new), selecione o proprietário e apenas o repositório desejado. Escolha um prazo de expiração e comece com **Pull requests → Read-only**. Para ler issues, código ou execuções, conceda a leitura correspondente. Permissões de escrita são opcionais e só devem ser habilitadas quando necessárias.
3. Informe o par organização/repositório, por exemplo `seatrunk/maracuja`. Cole o token somente no campo protegido do aplicativo. Clique em **Testar e conectar**. A validação consulta PRs abertos, inclusive se a lista estiver vazia. A organização pode exigir aprovação do token.
4. Escolha uma aba para consultar o [MCP oficial](https://github.com/github/github-mcp-server). As listas pedem até 15 entradas por vez. A leitura de arquivos exibe até 32 mil caracteres. Clique em **Vincular cartão** para importar uma issue ou um PR aberto. O título e link ficarão visíveis à equipe do projeto. Cada vínculo importa uma vez.
5. Repita para outros repositórios. Para trocar uma credencial, desconecte e conecte outra vez. Desconectar remove os vínculos, pedidos e permissões locais do repositório, mantendo os cartões. Remova também o webhook e revogue o token ou autorização no GitHub.

As credenciais que habilitam o ChatGPT e a chave SSH do atualizador são independentes. A conexão usa por padrão `https://api.githubcopilot.com/mcp/`. A variável de servidor `GITHUB_MCP_URL` substitui o destino de **todas** as credenciais MCP. Só use um servidor de confiança. O adaptador antigo de leitura configurado por `GITHUB_REPO` e `GITHUB_MCP_TOKEN` continua disponível ao administrador no projeto inicial.

## OAuth opcional

Para usar o botão **Autorizar pelo GitHub**, registre uma [OAuth App](https://github.com/settings/developers) com callback na raiz HTTPS da instalação, incluindo a barra final. Para o piloto, use `https://maracuja.margalho.xyz/`. Configure `GITHUB_CLIENT_ID` e `GITHUB_CLIENT_SECRET` no ambiente privado do serviço e reinicie o Maracujá. A autorização solicita o escopo amplo `repo`. Prefira o token granular para restringir no próprio GitHub quais repositórios podem ser acessados.

A autorização usa PKCE e um estado descartável de dez minutos vinculado à sessão e ao projeto. Conclua na mesma aba. O servidor cifra as credenciais e segredos de webhook com AES-256-GCM. A chave fica em `integrations.key`, na pasta de dados, com modo 0600 ao criar em Unix. Um backup da pasta contém tanto os dados quanto a chave. Proteja-o como segredo e restaure os dois juntos. A perda da chave exige reconexão. As propostas de alteração podem conter código e ficam no banco do projeto. Não envie segredos em pedidos.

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
