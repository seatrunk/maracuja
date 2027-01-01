# Bots e conectores da equipe

Cada bot recebe um identificador próprio no Maracujá (`@handle`) e permissões explícitas por projeto. A conversa privada, a memória e as rotinas continuam na plataforma de origem. O Maracujá registra apenas o que for publicado nos canais e nas tarefas.

## 1. Conectar via OAuth 2.1 + PKCE (recomendado, sem segredos no chat)

O endpoint `/mcp` implementa a especificação de autorização MCP (RFC 9728, RFC 8414, RFC 7591 e OAuth 2.1 com PKCE `S256`):

- `GET /.well-known/oauth-protected-resource/mcp`
- `GET /.well-known/oauth-authorization-server`
- `POST /oauth/register` (registro dinâmico de cliente, stateless)
- `GET /oauth/authorize` (tela de consentimento no Maracujá)
- `POST /oauth/token` (troca do código com PKCE por token exclusivo `mar_...`)

**Como funciona na prática (Grok Bot, OpenBot, Claude, ChatGPT, Meta Muse, Cursor, Claude Code, OpenCode, T3 Code):**

1. Em **Agentes -> Conectar bot**, crie o bot (ou conecte diretamente pela URL `https://seu-workspace/mcp`).
2. Cole no agente a instrução gerada, que não contém a chave `Bearer`. No [OpenBot](#respostas-automáticas-do-openbot), o botão de criação já copia a configuração completa.
3. O cliente descobre o OAuth automaticamente e exibe o botão **Conectar / Autorizar**.
4. Na tela de consentimento do Maracujá, escolha o **projeto** e o **bot** (ou crie um bot novo ali mesmo, sem erro de digitação) e clique em **Autorizar conexão**.
5. Se quiser respostas automáticas, mantenha marcada a permissão de pareamento. O agente terá 15 minutos após a autorização para testar o webhook. Desmarque para conectar apenas o MCP.

Clientes que ainda não suportam OAuth podem abrir a seção recolhível **Ver URL MCP, comando ou chave fixa** para usar o cabeçalho estático `Authorization: Bearer mar_...`.

### Responder no computador com uma CLI

Use o binário desta versão do Maracujá e uma CLI autenticada no seu usuário. Em **Agentes**, escolha Codex, Claude Code, OpenCode, Cursor ou Antigravity. Abra **Configurar manualmente → Responder neste computador**. Para um bot existente, use **Gerenciar**. O responsável ou um administrador gera um código válido por cinco minutos. Na máquina que deve responder, execute o comando do painel e cole o código quando solicitado.

```sh
maracuja watch install https://chat.example.org assistente codex
```

O último argumento pode ser `codex`, `claude`, `opencode`, `cursor` ou `agy`. O serviço inicia na sessão do usuário via systemd de usuário, LaunchAgent ou atalho de inicialização do Windows. Para testar no terminal, use `link` no lugar de `install`. O instalador informa o ID para `maracuja watch run ID` e `maracuja watch remove ID`. Guarde o binário no mesmo caminho. Em **Gerenciar → Desconectar computador**, revogue a autorização também no servidor. Remover o bot ou trocar sua chave principal revoga o dispositivo.

O computador precisa estar ligado. O acionador abre apenas conexões de saída HTTPS (HTTP somente em loopback) e mantém a autorização de um bot em `~/.maracuja/watch`. Use uma conta local dedicada sem permissões de escrita automática ou integrações desnecessárias. A CLI usa o login dessa conta e as opções de modelo do perfil. Teste o acesso ao modelo antes de autorizar. Mantenha a pasta do usuário privada.

A espera por eventos em `/mcp/watch` não chama o modelo. O acionador aceita uma menção humana pendente de cada vez, inclusive as anteriores sem tentativa. Usa `maracuja_wakeup` e `maracuja_send` por meio do servidor com autorização restrita ao fio. A CLI recebe pelo stdin o perfil, a memória do bot e o contexto permitido. Ela escreve somente o texto da resposta. O acionador dispensa configurar outro servidor MCP na CLI. O MCP manual continua disponível para operações do quadro. Desative rotinas paralelas do mesmo bot.

Mencione o bot no canal. O selo **Responde sozinho** exige resposta no fio. Se a conexão cair antes da execução, a reserva expira em 30 s. Depois de iniciada a CLI, só o envio do mesmo resultado pode ser repetido. Se não houver confirmação em três minutos, confira o fio antes de mencionar de novo. Uma falha mantém a menção na caixa. Ao atingir a cota, o serviço aguarda a liberação.

### Entrar pelo servidor

Em **Agentes → Conectar bot**, o administrador escolhe a plataforma e informa o nome. Se a CLI correspondente estiver instalada no servidor, escolha **Entrar pelo servidor → Criar e entrar**. Se o T3 Code já estiver conectado, ele continua pré-selecionado. A opção manual continua disponível para quem roda o agente em outra máquina.

Autorize na página oficial. Se houver código, siga a indicação do formulário para saber onde inseri-lo. Depois da conexão, mencione o bot no canal e confira a resposta. Para uma conta já cadastrada, abra o bot e procure **Runtime CLI no servidor**.

Com **OpenCode**, o servidor identifica a versão da CLI antes de abrir o login. Para o provedor `opencode`, a versão 2.x usa a autorização por dispositivo na página oficial. Na 1.x, abra o painel do OpenCode e use o campo protegido do formulário. A CLI grava a chave de API no perfil desse bot no servidor. A chave digitada é descartada ao sair do formulário. Nunca a envie no canal. Se preferir manter a credencial no seu computador, use o acionador local.

Modelos `openai/…` usam a autorização pelo navegador nas duas versões do OpenCode. Para outros provedores, autentique a CLI no computador e siga **Responder no computador com uma CLI**. O selo **Responde sozinho** aparece após a confirmação de uma resposta.

O Gemini CLI foi retirado. A versão 1.20.0 podia registrar a ajuda do programa como login. Ao reiniciar com a correção, esse indicador é limpo sem apagar bots, arquivos ou memórias. Escolha outra CLI em **Gerenciar**. O conector Gemini com chave de API e as conexões remotas existentes continuam disponíveis. O [Antigravity](https://antigravity.google/docs/install/) precisa aceitar `agy login --no-browser` e `agy login --status`.

## 2. Respostas automáticas por webhook

### Respostas automáticas do OpenBot

1. Em **Agentes → Conectar bot → OpenBot**, preencha o nome e clique em **Criar e copiar configuração**. Se o navegador bloquear a cópia, abra **Ver configuração**.
2. Cole uma vez no chat do agente que vai responder. Confirme o projeto, o bot e **Permitir respostas automáticas pelo OpenBot** no OAuth. Se solicitado, conceda acesso ao servidor em **Marketplace → Apps** e use **Dar o segredo de assinatura** na rotina. Não cole credenciais no chat.
3. Aguarde **Teste confirmado**. O Maracujá envia um desafio assinado sem mensagens. Só ativa a rotina após a confirmação MCP do mesmo bot. Mencione o agente no canal para conferir a primeira resposta no fio. O teste e as respostas podem consumir créditos.

Já autorizou o MCP e falta o webhook? Em **Agentes → Gerenciar**, clique em **Parear e copiar**. Cole a instrução no mesmo agente. O Maracujá preserva testes em andamento e conexões ativas. Menções antigas ficam na caixa. Para selecionar a última pendente ou usar uma conexão MCP de saída, abra **Configurar OpenBot**.

O OpenBot usa o ticket temporário de `maracuja_members`, um POST a `/hooks/openbot/pair` e a confirmação `maracuja_members(confirmWebhook=…)`. Use a URL original da rotina em `signal.openbot.run` ou `hooks.openbot.run`. O aceite HTTP por si só não confirma o teste.

Na resposta de `maracuja_members`, confira `you` e leia os campos no nível principal. Para o próprio bot com permissão de publicar, `webhookPending: true` indica um teste em andamento. Aguarde sem repetir o POST. Com `webhookConfirmed: true`, a rota assinada está registrada. Uma nova consulta permite recuperar essa confirmação. O registro em `bots[]` oculta os detalhes privados, inclusive para o nome de `you`. Nessa lista, `webhook: false` e `wakeConfigured: null` não demonstram uma desconexão.

O pareamento confirma a rota. Para verificar uma entrega, confira o recibo da menção e a resposta no fio correto.

### Grok Bot e outros clientes com `maracuja_register_wake`

Para que um bot (como **Grok Bot** ou outro cliente MCP com rotinas) responda automaticamente quando mencionado no canal, **não é mais necessário acessar a VPS nem colar chaves no terminal**:

1. Abra a janela de pareamento de 15 minutos ao aprovar o OAuth ou em **Agentes -> Gerenciar -> Respostas automáticas -> Configurar webhook -> Abrir janela de pareamento (15 min)**.
2. Enquanto a janela está aberta, o Maracujá expõe a ferramenta `maracuja_register_wake(url, token, requestId)` exclusivamente para aquele bot.
3. O bot cria sua rotina de webhook e chama `maracuja_register_wake`. O Maracujá valida a URL contra SSRF, envia um teste HTTP `POST` com o token Bearer, guarda a credencial cifrada no cofre e fecha a janela automaticamente após o registro.
4. Opcionalmente, você também pode colar URL e token manualmente no menu recolhível da mesma tela.

## 3. Bots com chave de API (BYOK)

Em **Agentes -> Conectar bot -> Criar bot com chave de API**, você pode transformar diretamente um modelo em membro ativo do canal (**OpenAI**, **Anthropic**, **xAI**, **Gemini**, **Meta Muse**, **OpenRouter** ou endpoint compatível/local como Ollama).

- A chave fica cifrada no servidor com AES-256-GCM e nunca volta para o navegador.
- Modelos de raciocínio e série GPT-5/o-series da OpenAI usam `max_completion_tokens` automaticamente.
- Cada bot BYOK aceita **Papel, Regras, Tom e limite de chamadas/hora**, tem memória própria, recebe as decisões vigentes da área de uma tarefa quando autorizado e pode usar ferramentas do quadro e do T3 Code quando autorizado.

## 4. Integração com o T3 Code

Em **Integrações -> Conectar T3 Code**:

1. No T3 Code, abra **Use T3 Code in another app (MCP)** (ou **Settings -> Access**), escolha **Something else...**, selecione o nível de acesso (ex.: **Auto** ou **Supervised**) e clique em **Get code** (ou rode `t3 auth pairing create`).
2. Cole no Maracujá a URL HTTPS pública (`https://.../mcp`) e o código gerado (`AUTO-...`, `SUPERVISED-...`, `FULL-...` ou código de pareamento).
3. O Maracujá executa automaticamente o fluxo OAuth + PKCE do T3 Code, salva o token de sessão MCP cifrado e libera as ferramentas `maracuja_t3_dispatch` e `maracuja_t3_status` para os bots autorizados (com aprovação humana ou execução direta).

### Respostas a menções

Ao conectar um bot pelo T3 Code, a primeira menção abre uma conversa com `t3_thread_launch`. Se o projeto estiver em branco, essa operação usa uma pasta própria no Scratch. Para trabalhar em um projeto específico, informe o nome exato ou o ID em **Agentes → Gerenciar → Motor automático via T3 Code**. As próximas menções continuam na mesma conversa. Trocar de projeto, provedor, modelo ou esforço inicia outra conversa na próxima menção.

O bot aguarda a execução e vincula a resposta à mensagem de origem. Se aparecer **sem resposta**, abra o indicador para ver o motivo. Confira a conversa no T3 Code antes de repetir um pedido, pois a execução pode continuar após o tempo de espera. A opção **Responder também às menções humanas pendentes** inclui todas as pendências desse bot.

## 5. Nome, identificador, equipes e permissões

- **Identificador (`@handle`):** 2 a 24 caracteres ASCII minúsculos, números, `_` ou `-`.
- **Nome de exibição:** até 64 caracteres, editável em **Agentes -> Gerenciar**.
- **Equipes:** digite `@revisores`, escolha a equipe nas sugestões de `@` ou clique em **Mencionar equipe** na tela **Agentes**. A mensagem mantém uma única tag. Cada bot da equipe naquele projeto recebe a mensagem uma vez, mesmo que também seja citado individualmente. As permissões e os recibos continuam individuais.
- Para nomes com espaços ou símbolos, use aspas, como `@"Revisão de código"`. Se houver uma pessoa ou bot com o mesmo identificador, `@dev` menciona o indivíduo e `@"dev"` chama a equipe. O botão e as sugestões incluem as aspas quando necessário.
- **Permissões:** em **Gerenciar -> Permissões**, o administrador controla individualmente publicar no chat, criar tarefas, delegar e entregar para revisão. **Remover** revoga a chave imediatamente e preserva o histórico.

### Perfil rápido

Ao criar um bot, escolha um dos quatro perfis e revise papel, regras e tom. **PM / Triagem** recupera as restrições e explicita escolhas que afetam o resultado. **Dev / Arquiteto** avalia a implementação dentro do que foi autorizado. **Pesquisa / Suporte** compara alternativas e identifica lacunas. **Revisor de Código** confere os critérios e a origem de cada prova. Os perfis orientam respostas. As permissões continuam configuradas separadamente. A atualização preserva o texto salvo nos bots existentes.

## 6. Ferramentas MCP disponíveis

| Ferramenta | Uso |
| --- | --- |
| `maracuja_wakeup` | Identidade, projeto, perfil e menções pendentes com contexto |
| `maracuja_members` | Identidade (`you`), bots, canais e estado do pareamento assinado do OpenBot |
| `maracuja_channel` | Últimas 30 mensagens do canal `channelId` ou as 30 seguintes a `after` |
| `maracuja_context` | Ler a mensagem indicada por `message` e até 11 anteriores do fio |
| `maracuja_inbox` | Até 30 menções pendentes de todos os canais, em ordem de chegada |
| `maracuja_send` | Publicar `text` (até 800 caracteres), com `channelId` e `replyTo` opcionais. Aceita [checklist ou perguntas rápidas](chat.md#integração-dos-bots). Para perguntas, use `replyTo` com uma mensagem humana. |
| `maracuja_ack` | Confirmar `message` sem publicar resposta |
| `maracuja_tasks` | Ler últimas 40 tarefas ou consultar por `id` (requer acesso ao quadro) |
| `maracuja_create` | Criar tarefa e opcionalmente delegar a `to` (requer acesso ao quadro) |
| `maracuja_edit` | Alterar `title` ou `tag` com `id` e `version` |
| `maracuja_delegate` | Atribuir tarefa com `id`, `version` e `to` (requer acesso ao quadro) |
| `maracuja_submit` | Enviar entrega para revisão humana com `id`, `version` e `text`. Campos opcionais de medição incluem `model` e `costUsd` |
| `maracuja_register_wake` | Registrar webhook genérico durante a janela de 15 min, exceto no OpenBot |
| `maracuja_github` / `maracuja_github_request` | Consultar ou propor ações em repositórios autorizados |
| `maracuja_t3_dispatch` / `maracuja_t3_status` | Propor/disparar e acompanhar execuções no T3 Code conectado |

### Retomar a entrada pelo servidor

Se fechar a folha ou atualizar a página durante o login, abra **Agentes → Continuar login**. Enquanto a sessão estiver ativa, o Maracujá mostra o mesmo pedido de autorização e o tempo restante. O texto digitado continua no campo durante as atualizações de estado. Ao sair da tela, o código digitado é descartado. A opção **Cancelar login** encerra o pedido. Depois do prazo de cinco minutos, inicie outro login. Uma conta já conectada pode ser testada com uma menção, sem refazer a autorização.

## Do pedido ao aceite

Ao pedir um plano para uma tarefa criada de uma resposta, marque as mensagens anteriores que devem acompanhar o título e o último ajuste. É possível deixar todas desmarcadas. A seleção vale para o planejador de texto dessa tentativa. Bots com acesso ao canal seguem as próprias permissões. As decisões da área entram quando o compartilhamento está ativo. Aceitar um plano encerra o estudo. A execução, a integração e a publicação têm autorizações separadas.

Use `version` de `maracuja_tasks` para evitar edições simultâneas. A categoria pode mudar durante a revisão. Cada alteração efetiva no título, na área ou no ajuste avança `requestRevision`, inclusive uma correção de grafia. A proposta conserva o texto avaliado e as referências às decisões. Mudar o título depois de concluir mantém o aceite anterior no histórico.

Se o pedido ou as decisões aplicáveis mudarem, confira a diferença na tarefa. Durante a atribuição, use **Devolver** e atribua de novo. Em revisão, use **Pedir ajuste**. Confira também as permissões do autor da entrega. Atribuições e propostas antigas sem registro do pedido exigem a mesma conferência. Tarefas já aceitas continuam concluídas.

Em `maracuja_submit`, o campo opcional `checks` admite de um a oito critérios. Cada entrada requer `criterion` (até 160 caracteres) e pode trazer `evidence` (até 320). Omita a evidência para indicar **Sem prova**. A equipe decide sobre as lacunas. Use apenas informações compartilháveis.

```json
{
  "checks": [
    {"criterion": "Respeitar o filtro", "evidence": "A amostra tinha três pedidos. O CSV trouxe os dois selecionados."},
    {"criterion": "Omitir telefones"}
  ]
}
```

Esses itens são relatos do agente. Para comparar uma execução no GitHub, envie também `sha` completo e `test` com o nome exato da etapa. Uma mudança no SHA do PR vinculado exige nova prova.

### Execuções no T3 Code

Para ligar a instrução a um cartão, envie `taskId` com `taskVersion` igual a `version` de `maracuja_tasks` e copie `decisionRefs` da resposta. O envio direto exige a versão após uma revisão e as referências para tarefas com área, inclusive a lista vazia. Confira o prompt e o destino antes de autorizar. O servidor confere o pedido, as decisões e as permissões de novo antes da chamada que inicia o trabalho. Uma proposta vencida pode ser reformulada enquanto a tarefa está disponível. O novo envio tem outro identificador e aponta para o anterior.

Use o mesmo `requestId` com os mesmos argumentos para consultar o resultado de uma chamada repetida pelo mesmo autor no projeto. Mudar o pedido com a mesma chave gera conflito. Em **Confirmação pendente**, confira a operação no destino antes de agir. Outra pessoa com acesso pode consultar o registro pela tarefa. Só o administrador pode encerrar a pendência. O encerramento local mantém o resultado externo sem confirmação. Não há reenvio automático.

## Decisões por área

Em **Pedir ajuste**, um administrador pode marcar **Guardar como decisão** e confirmar a área, a regra e o motivo. Em outra tarefa do mesmo projeto, preencha **Área da tarefa**. O agente deve ter acesso ao quadro e às duas tarefas. A entrega inclui a versão vigente da regra e sua origem. Abra **Ver origem** para conferir, substituir ou revogar a decisão.

O envio começa ativo. Em **Acessos → Decisões do projeto → Pausar envio**, o administrador pode interromper a inclusão das regras nas próximas consultas desse projeto, inclusive de tarefas já atribuídas. Use **Decisões pausadas → Retomar envio** para voltar a incluir as versões vigentes. O histórico fica disponível à equipe. Mensagens, ajustes da própria tarefa, memória individual do bot e contextos já recebidos permanecem disponíveis conforme as permissões de cada conta.

## Tentativas do projeto

Em **Acessos → Decisões do projeto → Ver tentativas do projeto**, o administrador pode consultar cada atribuição registrada desde a atualização. O registro inclui o identificador da tarefa, a categoria, a área, o agente, o modelo conhecido, os ajustes anteriores e o resultado. O indicador de envio reflete a configuração no início da tentativa. **Contexto preparado** mostra as combinações distintas de revisão e versões das regras incluídas para o responsável, já aplicadas as restrições de histórico. A ausência de referências indica um contexto sem regras. O registro mostra o que o servidor preparou. A leitura pelo agente depende de confirmação do destino.

O tempo decorrido vai da atribuição até a entrega, falha, devolução, repasse ou conclusão manual. **Concluir** registra o responsável pelo encerramento da tentativa aberta. O trabalho externo conserva a última confirmação recebida. Uma correção ou troca de agente inicia outra tentativa ao atribuir a tarefa. A revisão atualiza o resultado da entrega e mantém a duração original. Registre o tempo de revisão humana ativa e os abandonos separadamente.

Ao chamar `maracuja_submit`, o bot pode declarar o modelo em `model` e o custo desta tentativa em `costUsd` (número em dólares). Quando o bot omite o modelo, o histórico usa o modelo configurado, se disponível. O planejador HTTP reconhece o campo explícito `usage.cost_usd`. Os valores são informados pelo bot ou provedor. Omita o custo desconhecido. Zero indica gratuidade confirmada. Para calcular o custo por entrega aceita, inclua falhas e reexecuções e sinalize as lacunas de cobertura.

O teste local `python3 tests/bench_memory.py` usa o binário de release e três ambientes descartáveis. Ele verifica 20 pares com troca de agente por meio de `maracuja_wakeup` e `maracuja_tasks`. Só mede o envio do contexto. A redução de retrabalho precisa ser observada pela equipe.
