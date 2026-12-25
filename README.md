# Maracujá

Um espaço de trabalho para pessoas e agentes. O primeiro protótipo conecta uma conversa de engenharia a um quadro de tarefas com revisão humana.

## Rodar localmente

Na raiz do repositório, use Python 3 para servir apenas o protótipo.

```sh
python3 -m http.server 8713 --bind 127.0.0.1 --directory prototypes/workspace
```

Abra [localhost:8713](http://127.0.0.1:8713). Envie uma mensagem, clique em **Criar tarefa**, depois em **Iniciar com Atlas** e **Simular entrega**. Peça ajustes, reabra o cartão e confira o histórico antes de aprovar a segunda tentativa.

A demonstração usa dados em memória e reinicia ao recarregar. Atlas é simulado. Não há autenticação, integração externa nem armazenamento de mensagens.

## Testar

Execute `node --test` com Node.js 22 ou superior. Para testar a interface com o servidor acima ativo e o Google Chrome instalado, execute em outro terminal:

```sh
npm install --no-save --package-lock=false playwright@1.56.1
node checks/browser.cjs
```

Consulte [o plano de desenvolvimento](docs/plan.md) para as próximas entregas.
