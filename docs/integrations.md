# Integrações

**Bots existentes do OpenBot e do Grok Bot** — [conecte os agentes à equipe](bots.md). As seções abaixo tratam das integrações independentes de planejamento e GitHub.

Defina as variáveis no ambiente do processo e reinicie. O servidor não lê arquivos .env automaticamente. Evite colocar tokens em comandos que fiquem no histórico do terminal. As chaves ficam no servidor. Não cole segredos no canal. Para URLs configuráveis, use HTTPS ou HTTP em localhost. O cliente não segue redirecionamentos.

## Modelos de linguagem

O adaptador envia uma requisição Chat Completions sem streaming. Defina a URL completa e o identificador aceito pelo servidor. Exemplo para um modelo já carregado no llama.cpp local:

```sh
export LLM_URL=http://127.0.0.1:8080/v1/chat/completions
export LLM_MODEL=qwen
./maracuja
```

Se o provedor exige autenticação, defina também `LLM_KEY`. Nenhum modelo é incluído no executável. A interface mostra a opção **LLM** em tarefas a fazer. O servidor envia o título e a última solicitação de ajuste com uma instrução de planejamento. A resposta fica no histórico compartilhado do cartão, limitada a 12 mil caracteres.

## Assistentes de planejamento por cartão

O adaptador anterior pode delegar um cartão a dois agentes pelo mesmo servidor MCP do [OpenBot](https://openbot.run/). O botão **OpenBot** usa o primeiro agente escolhido. **GrokBot** pode apontar para outro agente desse servidor ou consultar a API da xAI diretamente. A conexão vale para as tarefas do quadro. A resposta vai para revisão e fica visível à equipe. O chat geral não é sincronizado.

### Preparar o OpenBot

1. No servidor do OpenBot, crie ou escolha um agente dedicado ao Maracujá. Para a segunda rota, configure um agente com provedor **Grok**. Confirme o provedor na própria interface do OpenBot, pois a listagem MCP não informa o modelo. O [Grok no OpenBot](https://openbot.run/providers/grok) usa o Grok CLI. Para usar uma chave própria, disponibilize `XAI_API_KEY` no ambiente do servidor OpenBot e confira a conta ativa. Um login Grok já existente pode ter prioridade. Em modo MCP o Maracujá precisa apenas da chave MCP.
2. Selecione **Workspace only**, desative **Computer Use** e remova pastas extras. Mantenha segredos fora do alcance desses agentes. O provedor pode ler arquivos, rodar comandos e fazer chamadas de rede mesmo com limites de escrita. Confira o título e o ajuste do cartão antes de enviá-los.
3. Abra **Server Settings → MCP access → New connection** como administrador. Dê à conexão o nome Maracuja, desmarque **Select all** e selecione só os agentes que pretende usar. Conceda **Tasks**. As permissões de chat, arquivos, administração e ferramentas nomeadas são desnecessárias.
4. Para duas VPS, em **Where the app runs**, escolha **On another computer or in the cloud**. Deixe o redirecionamento OAuth vazio. Crie e copie a URL HTTPS completa e a chave exibida uma vez. A opção pública exige uma conta conectada ao servidor ou uma origem HTTPS própria. Na mesma VPS, se os processos compartilham a rede do host, pode usar a opção local e a URL de loopback informada pelo OpenBot.
5. O endereço público gerenciado passa pelo OpenBot Signal, que pode ler pedidos, chaves e respostas em trânsito. Para evitar esse intermediário, use uma origem HTTPS própria conforme o [guia remoto](https://github.com/openbot-hub/openbot/blob/main/docs/openbot-mcp-remote.md). Não exponha a Team API. Para revogar a conexão, use **MCP access**.

### Configurar os assistentes opcionais

Para conectar bots com memória própria, siga [Bots da equipe](bots.md). Para gerar planos independentes em cartões, use o comando abaixo na pasta da versão instalada.

```sh
sudo python3 -I deploy/upgrade.py --planners
```

- A opção **1** pede a URL e a chave MCP sem eco no terminal. Verifique o domínio antes de fornecer a chave. O assistente lista os agentes permitidos. Escolha o destino de OpenBot e depois o agente Grok. Enter na segunda escolha mantém a rota de GrokBot como está.
- A opção **2** configura GrokBot diretamente pela xAI, consulta o catálogo e pede um modelo de texto. A conexão de OpenBot é mantida.
- A opção **3** atualiza o binário preservando as conexões. Para mudar as conexões depois, rode novamente o assistente do pacote em uso.

O assistente verifica o pacote, a sessão e a descoberta dos agentes ou modelos antes de parar o serviço. Ele salva o executável, o ambiente e a pasta de dados em um diretório privado em `/etc/maracuja/backup-*`. Faz uma breve parada apenas do Maracujá, sem alterar Caddy ou DNS. Se o serviço não confirmar a conta existente, tenta restaurar o binário e ambiente anteriores. A versão 0.3.0 adiciona as tabelas dos bots. Proteja os backups, que contêm segredos, e remova cópias antigas depois de verificar o funcionamento. Em uma instalação nova use primeiro o [guia da VPS](vps.md) e crie o administrador.

Recarregue a tela e abra **Agentes → Testar conexão**. Somente o administrador pode testar e iniciar tarefas externas. O teste consulta o catálogo e confirma a presença do agente ou modelo. Não mede saldo nem executa inferência. Para o teste completo, crie um cartão de exemplo sem informação privada, selecione o agente e inicie uma tentativa. Essa chamada pode ter custo.

### Configuração manual

| Variável | Finalidade |
| --- | --- |
| `OPENBOT_MCP_URL` | URL completa do servidor MCP. Preserve o caminho gerado, sem acrescentar /mcp. |
| `OPENBOT_MCP_KEY` | Chave de acesso dessa conexão, sem prefixo Bearer. |
| `OPENBOT_MCP_AGENT_ID` | ID do agente de OpenBot. |
| `GROK_OPENBOT_AGENT_ID` | ID do agente Grok no mesmo servidor. Se preenchido, GrokBot usa somente MCP, mesmo na presença de uma chave xAI local. |
| `XAI_API_KEY`, `GROK_MODEL` | Para a API direta, na máquina do Maracujá, deixe `GROK_OPENBOT_AGENT_ID` vazio e configure chave e modelo. |
| `GROK_URL` | URL completa de Chat Completions. O assistente usa https://api.grok.com/v1/chat/completions. A configuração manual mantém o padrão anterior https://api.x.ai/v1/chat/completions. |

Com as variáveis definidas no processo, `./maracuja --openbot-agents` e `./maracuja --grok-models` consultam os catálogos sem iniciar o servidor. O teste de modelos deriva a rota /models de uma URL terminada em /chat/completions.

O cliente usa [MCP por HTTP](https://github.com/openbot-hub/openbot/blob/main/docs/openbot-mcp.md), com autenticação Bearer. Ele verifica `list_agents`, envia `start_task` uma vez por tentativa e chama `wait_for_task` com o recibo correspondente. Só importa o texto final, limitado a 12 mil caracteres. O limite total é de cinco minutos. Se faltar uma resposta humana, o serviço cair ou o tempo se esgotar, verifique o trabalho no OpenBot antes de repetir. O trabalho remoto pode continuar e uma nova tentativa cria outra tarefa. O Maracujá não alterna automaticamente para a API direta.

### Compatibilidade com a Team API local

Se nenhuma variável OPENBOT_MCP estiver definida, a configuração anterior da [Team API](https://github.com/openbot-hub/openbot/blob/main/src/main/team-api/route-agent-conversation.ts) continua disponível. Ele requer uma instância que exponha a API local e uma sessão autorizada. Não autentica pela interface desktop nem estabelece uma conexão WebRTC.

- `OPENBOT_URL` é a origem local da Team API, sem o caminho /v1.
- `OPENBOT_TOKEN` é o token Bearer de uma sessão autorizada a conversar com o agente.
- `OPENBOT_AGENT_ID` identifica o agente dedicado ao Maracujá.

O servidor envia a mensagem em `/v1/agents/{id}/messages` e consulta a conversa em `/v1/agents/{id}/conversation`. Usa protocolo 7 e pede um marcador aleatório na resposta para não importar mensagens de outros trabalhos. Se o agente omitir o marcador ou o prazo de 90 segundos expirar, verifique o OpenBot antes de repetir. Uma falha local não cancela trabalhos já recebidos pelo host.

Escolha um agente isolado, sem ferramentas de escrita ou acesso a segredos. As permissões efetivas são as do host OpenBot. Inspecione o título e o último ajuste antes do envio. O texto pode ter sido escrito por outro membro e o agente pode executar ações antes da revisão no Maracujá.

## GitHub MCP

Configure `GITHUB_REPO` no formato `seatrunk/maracuja` e `GITHUB_MCP_TOKEN` com acesso de leitura ao repositório escolhido. O token da integração de desenvolvimento do ChatGPT não é transferido para o aplicativo. A página **GitHub** mostra o comando de consulta apenas ao administrador.

O cliente conecta ao [servidor oficial](https://github.com/github/github-mcp-server) em `https://api.githubcopilot.com/mcp/`. A variável `GITHUB_MCP_URL` permite outra URL confiável com Streamable HTTP. O único método de ferramenta chamado é `list_pull_requests`, com até 15 PRs abertos. O cliente solicita modo de leitura e monta links apenas para o repositório configurado. O servidor MCP deve retornar a lista em conteúdo JSON textual, via JSON-RPC ou SSE. Não há criação de issues, escrita, merge, autorização OAuth interativa ou transporte stdio.
