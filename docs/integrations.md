# Integrações

Defina as variáveis no ambiente do processo e reinicie. O servidor não lê arquivos .env automaticamente. Evite colocar tokens em comandos que fiquem no histórico do terminal. As chaves ficam no servidor. Não cole segredos no canal. Para URLs configuráveis, use HTTPS ou HTTP em localhost. O cliente não segue redirecionamentos.

## Modelos de linguagem

O adaptador envia uma requisição Chat Completions sem streaming. Defina a URL completa e o identificador aceito pelo servidor. Exemplo para um modelo já carregado no llama.cpp local:

```sh
export LLM_URL=http://127.0.0.1:8080/v1/chat/completions
export LLM_MODEL=qwen
./maracuja
```

Se o provedor exige autenticação, defina também `LLM_KEY`. Nenhum modelo é incluído no executável. A interface mostra a opção **LLM** em tarefas a fazer. O servidor envia o título e a última solicitação de ajuste com uma instrução de planejamento. A resposta fica no histórico compartilhado do cartão, limitada a 12 mil caracteres.

## GrokBot

Nesta versão, GrokBot é o nome do adaptador de Grok por API compatível com Chat Completions. Defina `XAI_API_KEY` e `GROK_MODEL` com o identificador habilitado na sua conta. `GROK_URL` usa por padrão `https://api.x.ai/v1/chat/completions`. Uma URL alternativa precisa aceitar esse contrato e receberá a credencial. Não há dependência de uma instalação do Grok CLI.

## OpenBot

O adaptador usa a [Team API do seatrunk/openbot](https://github.com/seatrunk/openbot/blob/main/src/main/team-api/route-agent-conversation.ts). Ele requer uma instância que exponha a API local e uma sessão autorizada. Não autentica pela interface desktop nem estabelece uma conexão WebRTC.

- `OPENBOT_URL` é a origem local da Team API, sem o caminho /v1.
- `OPENBOT_TOKEN` é o token Bearer de uma sessão autorizada a conversar com o agente.
- `OPENBOT_AGENT_ID` identifica o agente dedicado ao Maracujá.

O servidor envia a mensagem em `/v1/agents/{id}/messages` e consulta a conversa em `/v1/agents/{id}/conversation`. Usa protocolo 7 e pede um marcador aleatório na resposta para não importar mensagens de outros trabalhos. Se o agente omitir o marcador ou o prazo de 90 segundos expirar, verifique o OpenBot antes de repetir. Uma falha local não cancela trabalhos já recebidos pelo host.

Escolha um agente isolado, sem ferramentas de escrita ou acesso a segredos. As permissões efetivas são as do host OpenBot. Inspecione o título e o último ajuste antes do envio. O texto pode ter sido escrito por outro membro e o agente pode executar ações antes da revisão no Maracujá.

## GitHub MCP

Configure `GITHUB_REPO` no formato `seatrunk/maracuja` e `GITHUB_MCP_TOKEN` com acesso de leitura ao repositório escolhido. O token da integração de desenvolvimento do ChatGPT não é transferido para o aplicativo. A página **GitHub** mostra o comando de consulta apenas ao administrador.

O cliente conecta ao [servidor oficial](https://github.com/github/github-mcp-server) em `https://api.githubcopilot.com/mcp/`. A variável `GITHUB_MCP_URL` permite outra URL confiável com Streamable HTTP. O único método de ferramenta chamado é `list_pull_requests`, com até 15 PRs abertos. O cliente solicita modo de leitura e monta links apenas para o repositório configurado. O servidor MCP deve retornar a lista em conteúdo JSON textual, via JSON-RPC ou SSE. Não há criação de issues, escrita, merge, autorização OAuth interativa ou transporte stdio.
