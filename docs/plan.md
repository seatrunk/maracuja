# Arquitetura local e evolução

## Versão 0.1

- A interface em `web/` usa módulos JavaScript nativos. O servidor entrega apenas quatro arquivos estáticos de uma lista explícita.
- `server.mjs` escuta no endereço de loopback. Cada aba recebe um estado inicial pelo fluxo de eventos HTTP em `GET /api/events`. O cliente ignora estados de revisão anterior. A reconexão reenvia o estado atual. `GET /api/state` fornece a mesma visão sob demanda.
- `POST /api/commands` recebe mensagens, cria tarefas e registra ações. O cliente envia a versão do histórico para alterar uma tarefa. O servidor responde com 409 se a versão mudou.
- `backend/store.mjs` usa transações SQLite para salvar cada mudança com a revisão do espaço. O vínculo único com a mensagem impede cartões duplicados. A aprovação se aplica à proposta mais recente.
- `backend/atlas.mjs` gera planos e resumos por regras. Após reiniciar, o servidor procura tarefas em execução e retoma a tentativa sem criar outra. Apenas o próprio servidor pode registrar uma entrega de Atlas.

## Próximas decisões

1. Antes de expor a aplicação em rede, implementar autenticação, isolamento por workspace e permissões verificadas no servidor. Separar aceitação do plano e conclusão da implementação ao introduzir execução real.
2. Substituir o envio do histórico completo por paginação, eventos incrementais e recuperação por cursor. Medir o custo com conversas longas antes de trocar a stack. Avaliar React, TypeScript e Vite para a interface e Go com PostgreSQL para uso compartilhado.
3. Tornar a execução independente do processo HTTP. Incluir limites de tempo, cancelamento, auditoria e autorização de cada ferramenta.
4. Integrar GitHub por MCP inicialmente em leitura e validar quais APIs de OpenBot e GrokBot serão usadas. Manter segredos fora do navegador.

## Para contribuir

Use uma branch por entrega. Rode `npm test` e confira o fluxo com duas abas antes do merge. Ao mudar a interface, verifique as larguras de 390, 820 e 1440 px. Registre no PR as limitações de teste e as mudanças no banco. Preserve os bancos existentes e nunca inclua dados locais em commits.
