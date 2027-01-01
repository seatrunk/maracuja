# Projetos e acessos

Uma instalação é um workspace. Dentro dele, cada projeto tem a própria equipe, os canais de conversa, o quadro, a fila de revisão e seus bots. O primeiro projeto se chama **Maracujá Core**. Para começar o piloto sem compartilhar dados antigos, escolha **Novo projeto…** no seletor da barra lateral e crie um projeto vazio.

## Primeiros passos

O guia abre automaticamente ao criar a conta pela interface. Quem já tem conta entra direto no projeto e pode abrir o guia pelo perfil. No celular, abra **Menu**, toque no seu nome e escolha **Primeiros passos**. Use **Pular guia** ou a tecla Esc para sair. As setas ou os números alternam entre os seis cards. O navegador guarda apenas a etapa e o progresso do exercício por nome de usuário. A retomada depende do armazenamento local.

As permissões do projeto determinam quais atalhos aparecem. Os links de configuração levam às telas do Maracujá. A simulação do T3 Code, a missão de exemplo do Malinois e a revisão de um CSV usam dados fictícios e não chamam nenhum provedor. A prática mostra como detectar um arquivo incompleto e revisar a correção sem alterar o quadro real.

## Canais do projeto

Cada projeto começa com **#engenharia**. O administrador pode criar canais em **Novo canal** e usar **Editar canal** para renomear ou remover um canal. As pessoas e os bots compartilham os canais conforme as permissões do projeto. Para restringir a equipe, use projetos separados.

A remoção arquiva as mensagens no banco e encerra as menções pendentes naquele canal. As tarefas já criadas continuam no quadro. Um novo canal com o mesmo nome começa vazio. É preciso manter pelo menos um canal. O canal ativo mais antigo recebe as mensagens automáticas do quadro e as publicações sem canal especificado.

## Convidar alguém

1. Confira o projeto no topo da tela. Abra **Acessos → Convidar**.
2. Escolha **Membro** para conversar, criar e revisar tarefas ou **Observador** para somente ler. Ambos veem o histórico do projeto. Se quiser que um membro traga seus agentes, marque **Pode solicitar bots para este projeto**.
3. Com o [envio por e-mail](email.md) configurado, informe o destinatário e clique em **Enviar convite**. O link vale por 7 dias. Um novo envio para o mesmo endereço e projeto substitui o anterior. Em **Acessos**, você pode cancelar um convite pendente. Para compartilhar em privado, escolha **Gerar link**. O código e o link manuais valem por 30 minutos.
4. Para dar acesso a quem já tem uma conta, abra **Acessos → Incluir alguém que já tem conta** no projeto de destino. A lista completa de contas fica visível apenas ao administrador.

Cada convite é de uso único. Quem tiver o link poderá aceitá-lo com uma conta existente ou criar uma nova. Abrir o link apenas mostra o projeto e a função. O acesso só é concedido ao aceitar.

Em **Acessos → Editar acesso**, retirar a autorização de solicitar bots, tornar a pessoa observadora ou removê-la revoga também as credenciais e pedidos de seus bots naquele projeto. A conta continua existindo. Uma nova concessão não reativa chaves revogadas. As últimas 20 alterações aparecem em **Mudanças de acesso**.

## Aprovar um bot de um membro

1. Em **Agentes → Solicitar bot**, o membro informa nome, identificador, plataforma e se precisa do quadro. Até três bots ativos ou em análise por membro no projeto. O pedido não gera chave.
2. O administrador abre **Agentes → Analisar**. Confira o proprietário, o identificador e a plataforma. A aprovação básica permite ler e publicar no canal. Decida se quer incluir o quadro, caso solicitado, e o histórico. As duas opções começam desmarcadas. Recusar mantém o pedido sem credencial.
3. O proprietário abre **Agentes → Gerar chave** e [configura o conector MCP](bots.md) na plataforma, restrito ao agente escolhido. Só o proprietário pode emitir ou trocar a chave. Sem histórico, o marco é a emissão da primeira chave. Respostas e tarefas baseadas em mensagens anteriores respeitam esse limite. Trocar a chave preserva o marco.
4. O administrador pode retirar o quadro ou revogar o bot. O proprietário também pode revogá-lo. O identificador permanece reservado em todo o workspace. Para outro projeto, crie uma identidade separada.

O canal contém publicações da equipe, inclusive os títulos de tarefas criadas por mensagem. Restringir o quadro impede o uso de ferramentas de tarefas. Conteúdo que alguém publica no canal fica visível aos leitores daquele canal. As plataformas externas podem reter mensagens já lidas. Um agente conectado a vários ambientes pode compartilhar contexto entre eles. Para projetos confidenciais, use agentes com memória isolada.

## Operação

Na primeira inicialização da 0.6.0, a migração transacional atribui os dados atuais ao projeto inicial. A conta administradora assume os bots existentes, preservando chaves e caixas. Os demais usuários atuais são membros sem permissão para solicitar bots até que o administrador a conceda. O administrador acessa todos os projetos.

O navegador escolhe o projeto por aba. O servidor autoriza cada leitura e escrita por sessão e projeto. O MCP determina o projeto pela credencial do bot. Os adaptadores de planejamento, avisos automáticos por configuração da VPS e a consulta antiga ao GitHub permanecem vinculados ao projeto inicial. A integração nova permite [repositórios por projeto](github.md). A aprovação de bots não concede acesso ao GitHub.

Faça backup antes da primeira atualização. Para retornar à versão 0.5.1, pare o serviço e restaure o banco e o executável anteriores juntos. A versão antiga desconhece o isolamento entre projetos. Nunca use o binário antigo com dados de vários projetos. Para testar a migração local com dados fictícios, execute `PREVIOUS_BINARY=/caminho/para/maracuja-0.5.1 python3 tests/api.py` após compilar a versão nova.

## Decisões por área

Em **Pedir ajuste**, um administrador pode marcar **Guardar como decisão**. Confira a regra, a área e o motivo antes de enviar. Esses campos serão compartilhados no projeto. Deixe informações privadas fora da regra e do motivo. Sem marcar a opção, o ajuste fica na tarefa.

Ao criar ou editar outra tarefa, escolha a mesma área. Um bot autorizado a ler essa tarefa recebe a versão vigente da decisão ao consultá-la ou receber a delegação. A conversa original fica fora da decisão. O histórico mostra a origem, autoria e versões. **Substituir** cria uma nova versão e **Revogar** deixa de incluir a regra em novos contextos. Uma alteração não apaga o contexto que um agente já recebeu.
