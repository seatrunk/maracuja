# Arquitetura 1.0

O executável reúne Axum e Tokio, um banco SQLite em modo WAL, os adaptadores e os recursos web. HTML, CSS, fonte e JavaScript nativo são incorporados na compilação. Alterações na interface exigem recompilar.

- **Identidade.** A primeira conta administra um espaço compartilhado. O servidor usa Argon2id para senhas e salva resumos de identificadores aleatórios de sessões e convites. A sessão tem validade de sete dias. Um semáforo limita a uma derivação de senha por vez.
- **Concorrência.** As mudanças de tarefa e o avanço da revisão do projeto ocorrem na mesma transação. A versão de uma tarefa é o tamanho de seu histórico. Uma decisão antiga recebe HTTP 409. O banco só permite uma tarefa por mensagem. A revisão do pedido e as versões das decisões são conferidas separadamente na entrega, no aceite e no despacho vinculado a uma tarefa.
- **Atualização.** O SSE envia um aviso. Cada cliente lê os dados autenticados em /api/state. O aviso de quem está escrevendo passa pelo mesmo canal, com canal, nome e hora do servidor, depois de conferir a sessão de quem recebe. Ele não é gravado nem avança a revisão. O servidor mantém uma cópia serializada de até 1 MiB, identificada pelo projeto, pelo canal e pela revisão. A identidade e as capacidades do usuário são calculadas a cada requisição. A consulta devolve as 100 mensagens mais recentes e todas as tarefas. O histórico de mensagens mais antigas permanece no banco.
- **Interface.** O quadro mostra cards em quatro colunas de largura fixa, e a tarefa abre num `dialog` modal, por cima do quadro ou da conversa. O tom de cada mensagem é guardado por identificador e só o das novas é calculado, então ele não muda quando a mais antiga sai da janela de 100. Quem digita avisa no máximo uma vez a cada 3 segundos, e o aviso vale 6 segundos para quem recebe. O módulo `maracujas.mjs` desenha as animações em SVG com um relógio só, que para quando nada à vista se mexe ou quando a pessoa pede menos movimento. Fruta girando indica trabalho em andamento, fora a marca, que gira sempre, e as respostas ao mouse e ao teclado.
- **Execução.** Há três vagas de execução local. As chamadas externas não seguram a conexão SQLite. Ao reiniciar, um plano interrompido volta à fila com aviso. Um envio interrompido ao T3 Code fica sem confirmação até conferência. Nenhum dos dois é reenviado automaticamente.
- **Limites.** O processo é único e atende loopback. Ainda falta paginação do quadro, carregamento incremental de mensagens, cancelamento de chamadas remotas e suporte a mais de um workspace.

## Piloto e distribuição

O piloto usa o domínio atual. Testar com uma segunda conta em um projeto novo, aprovar um agente com acesso parcial, revisar entregas e revogar o acesso. Medir o tempo até a primeira resposta, os pontos de dúvida na configuração, a memória por instalação e a recuperação de um backup. Antes de conectar repositórios, validar as [fronteiras de cada projeto](projects.md).

Próximas etapas propostas, sujeitas ao piloto

1. Validar [GitHub por projeto](github.md) com um repositório de teste e credenciais reais. Medir a latência do MCP e testar o procedimento operacional de revogação com uma execução em trânsito.
2. Validar instalação independente em máquina limpa, atualizações, exportação e restauração. Escolher licença, revisar dependências, histórico e segredos antes de qualquer publicação do código. Desacoplar a distribuição pública do atualizador do repositório privado.
3. Depois do piloto, usar **maracuja.cc** para apresentar o produto com dois caminhos, instalação própria e hospedagem gerenciada. Usar o mesmo núcleo nos dois. Uma primeira oferta gerenciada pode manter uma instalação isolada por cliente, com dados, credenciais e backups próprios. Validar custos de operação, monitoramento, suporte, política de retenção e portabilidade antes de anunciar preços. A separação de projetos dentro de um workspace não basta para separar clientes de hospedagem.

## Medição local histórica

Em Linux x86-64, comparar a revisão 0.1 e o build release 0.2 em três processos novos para cada versão. Usar bancos temporários vazios, criar uma conta na versão 0.2, inserir 25 tarefas e ler o estado 100 vezes por HTTP local com conexão persistente. Ler VmRSS e VmHWM em /proc/PID/status. Reportar a mediana das três rodadas, separando o pico durante a autenticação do uso após a carga.

| Métrica do servidor | 0.1 Node.js | 0.2 Rust |
| --- | ---: | ---: |
| RSS após a carga | 45,6 MiB | 6,1 MiB |
| Pico de RSS | 45,6 MiB | 24,7 MiB |
| Mediana de leitura do estado | 0,45 ms | 0,32 ms |

O navegador e o processo de inferência não entram na medição. Os resultados descrevem um teste pequeno, sequencial, com cache aquecido e uma sessão. Não representam o desempenho em produção.
