# Da conversa à entrega

## Primeiro corte

Cada mensagem pode originar uma tarefa. A tarefa tem uma origem estável e várias tentativas. A aprovação encerra a tarefa. Pedir ajustes registra o motivo e devolve a tarefa à fila com o histórico intacto.

O protótipo em JavaScript puro permite experimentar o fluxo sem instalar dependências da aplicação. Ele é descartável. Os cenários de teste documentam o comportamento esperado.

## Próximas entregas propostas

1. Criar o aplicativo React com TypeScript e Vite, com navegação por teclado e versão responsiva. Medir o tamanho inicial comprimido e investigar se ultrapassar 150 KB.
2. Adicionar API Go e PostgreSQL com autenticação, papéis e isolamento por workspace. Testar acesso cruzado, criação concorrente e aprovação por identidade sem permissão.
3. Persistir mensagens e tarefas. Usar chave única por workspace e mensagem de origem. Validar a reconexão de dois clientes e deduplicar eventos.
4. Executar tentativas em worker com cancelamento, limite de tempo e registro de eventos. Exigir autorização no servidor e associar cada decisão à tentativa e versão do artefato revisado.
5. Conectar GitHub via MCP com leitura limitada ao repositório escolhido. Validar as APIs de OpenBot e GrokBot antes de implementar adaptadores.

## Trabalho em paralelo

O responsável pela integração define exemplos de entrada, saída e erro antes de distribuir a tarefa. Uma frente cuida da interface, outra da API e persistência e uma terceira dos testes de aceitação. Alterações de contrato voltam para o integrador. Cada PR descreve como reproduzir o fluxo, resultados dos testes e limitações. A revisão humana antecede o merge.
