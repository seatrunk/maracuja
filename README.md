# Maracujá

Chat e Kanban para pessoas e agentes. A versão 0.1 roda em uma máquina, com um usuário local e o canal `#engenharia`. As abas abertas acompanham a mesma conversa. As mensagens, tarefas e decisões ficam no SQLite.

## Rodar

Com acesso ao repositório privado e Node.js 24 ou superior, execute:

```sh
git clone https://github.com/seatrunk/maracuja.git
cd maracuja
npm start
```

Abra [http://127.0.0.1:8713](http://127.0.0.1:8713). Não precisa instalar pacotes, configurar chaves ou subir um banco separado. Se a porta estiver ocupada, use `PORT=9000 npm start` e altere a porta no navegador.

Para trabalhar por SSH, mantenha a aplicação rodando na máquina remota e abra um túnel no computador onde está o navegador. Substitua o usuário e o servidor pelos seus.

```sh
ssh -N -L 8713:127.0.0.1:8713 usuario@servidor
```

## Experimente em duas abas

1. Envie “Criar testes para a API” e clique em **Criar tarefa**. O cartão também aparece na segunda aba.
2. Escolha **Iniciar com Atlas**. O bot cria um plano com base em palavras-chave. Para resolver uma tarefa por conta própria, use **Concluir manualmente**.
3. Peça um ajuste, reabra o cartão e inicie outra tentativa. Confira o histórico. **Aprovar** aceita o plano e encerra o cartão.
4. Digite `@atlas resumo` para consultar o quadro. Reinicie o servidor com Ctrl+C e `npm start` para ver os dados salvos.

## Dados e limites

O servidor escuta apenas em 127.0.0.1. Qualquer processo local com acesso à porta pode operar como o mesmo usuário. Não exponha a porta na internet. A integração com GitHub usada no desenvolvimento é separada do produto. Atlas é um bot por regras, sem LLM, MCP ou acesso a arquivos e repositórios.

Por padrão, a primeira execução cria exemplos em `data/maracuja.sqlite`. Para começar com um banco separado e vazio em Linux ou macOS, use `MARACUJA_DATA=data/pessoal MARACUJA_EMPTY=1 npm start`. Nas próximas execuções, mantenha o mesmo diretório. A opção de iniciar vazio nunca apaga dados existentes. Para fazer backup, pare o servidor e copie o diretório de dados inteiro.

## Testes

`npm test` roda os testes de domínio, API, sincronização e recuperação sem dependências externas e sem usar seus dados.

Para o teste opcional de interface, instale o Google Chrome e execute:

```sh
npm install --no-save --package-lock=false playwright@1.56.1
npm run test:browser
```

O teste abre um servidor temporário em memória para cada largura de tela. Veja também o [plano técnico](docs/plan.md).
