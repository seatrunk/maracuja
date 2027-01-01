# Maracujá ↔ Malinois · contrato JSON 1.0

**31/12/2026 · contrato de aplicação para implementação futura.** O Maracujá preserva a intenção e a decisão humana. O Malinois preserva o estado técnico, a execução e as evidências. Um cliente pode enviar um pedido e outro, com acesso próprio, retomar pela mesma intenção. A instalação do Malinois continua independente.

O arquivo normativo de estrutura é **maracuja-malinois.schema.json** (JSON Schema 2020-12). As regras de contexto e transição deste documento também são obrigatórias. Este pacote contém exemplos sintéticos e verificações offline. Não anuncia ferramentas MCP, rotas ou integrações já implantadas.

## 1. Mensagens

| Tipo | Direção | Efeito máximo |
| --- | --- | --- |
| `mission.submit` | Maracujá → Malinois | Registrar a revisão da intenção antes da triagem. `requestedMode` descreve o resultado pedido. |
| `mission.get` | Maracujá → Malinois | Consultar uma revisão e, opcionalmente, uma decisão. Nenhum modelo acionado, custo adicional ou mudança de estado. |
| `decision.answer` | Maracujá → Malinois | Registrar uma escolha humana autenticada e autorizada para uma pergunta ainda aberta. |
| `mission.status` | Malinois → Maracujá | Devolver o retrato autorizado da revisão, incluindo pergunta, resposta confirmada e recibo quando aplicáveis. |
| `error` | Malinois → Maracujá | Informar código estável e orientação de recuperação, sem diagnóstico privado. |

Cada solicitação recebe um `mission.status` ou `error`. A resposta ecoa `requestId`, `projectId`, `cardId`, `intentId` e `intentRevision`. Usar JSON UTF-8, sem chaves duplicadas. O contrato é fechado. Rejeitar propriedades extras, versões não acordadas, nomes desconhecidos, identificadores com espaços ou quebras de linha e números fora dos limites do esquema. O transporte rejeita um envelope ilegível ou sem correlação válida. Negociar uma versão antes de trocar mensagens. Se faltar suporte, suspender a troca, sem conversão automática em comando legado.

**Exemplo mínimo para recuperar a decisão 16** depois de perder a confirmação.

```json
{
  "protocolVersion": "1.0",
  "type": "mission.get",
  "requestId": "req-f",
  "projectId": "22",
  "cardId": "MAR-71",
  "intentId": "intent-663",
  "intentRevision": 3,
  "payload": { "decisionId": "dec-16" }
}
```

O resultado completo está em [10-resposta-recuperada.json](exemplos/10-resposta-recuperada.json). O objeto `payload.answer` confirma `dec-16/keep` enquanto `payload.decision` já contém a pergunta 17.

## 2. Identidade e versões

| Dado | Fonte e significado |
| --- | --- |
| Instância e ator | Vêm do contexto autenticado. O vínculo da conexão resolve projeto externo e repositório. Nenhum campo do JSON declara quem está fazendo o pedido. |
| `projectId` | `projects.id` da instalação Maracujá, em string decimal canônica positiva, sem zeros à esquerda e até 9223372036854775807. Exemplo `"22"`. |
| `cardId` e `cardVersion` | `maracuja_tasks.id`, como `"MAR-71"`, e `maracuja_tasks.version`, inteiro inclusive 0. Cada escrita leva a versão observada no quadro. |
| `intentId` | Criado e persistido pelo Maracujá antes do envio. Uma intenção pertence à instância de origem e ao projeto, vinculada ao cartão. Vários clientes compartilham o mesmo ID. Um cartão pode gerar outras missões com IDs novos. |
| `intentRevision` | Versão de conteúdo da intenção a partir de 1. Objetivo, público, sucesso, exemplos, exclusões, decisões e modo são imutáveis nessa revisão. O contador é independente do quadro e do pedido no Maracujá. |
| `currentIntentRevision` | Última revisão admitida. Uma revisão anterior tem estado `superseded` e permite no máximo inspeção. Uma revisão desconhecida não ganha um estado inventado. |
| `stateVersion` | Contador do Malinois para o estado da revisão. Incrementar em mudanças persistidas, inclusive escolha registrada. Na resposta a uma decisão exigir correspondência com `expectedStateVersion` da pergunta. |
| `attemptId` e `receiptVersion` | Identificam uma tentativa e a versão de seu recibo. Todo recibo exige `attemptId` no mesmo payload. Comparar a versão do recibo somente dentro da mesma tentativa. |
| `observedAt` | Instante UTC em calendário válido, com T e Z maiúsculos, segundos 00–59 e até nove casas opcionais. Serve para informar o momento da leitura. A ordem do estado depende das versões. |

**Retrato local obrigatório.** Antes do envio, persistir na origem a intenção comum e associar sua revisão ao `requestRevision`, título, área, ajuste vigente e às referências das regras aplicáveis, inclusive `decisionRefs` nas tuplas de tarefa, origem e versão. Revalidar esse retrato nas escritas e ao apresentar para aceite. Uma regra ou o seu compartilhamento pode mudar sem alterar `cardVersion`. Divergência invalida a decisão pendente para aquele retrato, exige nova leitura e, se o sentido mudou, uma nova revisão explícita. Não copiar o contexto privado para o protocolo.

## 3. Admissão e recuperação

1. **Antes de enviar.** Gerar e guardar um `requestId` ASCII de 1 a 96 caracteres por operação. Usar a identidade do cadastro autenticado da conta ou do bot na instalação e a chave da operação. Rotação de credencial preserva o cadastro. Recriar um bot com o mesmo nome cria outra identidade, sem herança de recibos, repetição de pedidos ou permissões do cadastro anterior. Revalidar o acesso do novo ator à missão compartilhada separadamente.
2. **Ao receber.** Verificar identidade, projeto, cartão, leitura e ação vigentes. Conferir repetição de operação já registrada antes de rejeitar uma versão avançada pela própria escrita. Nunca devolver dados anteriormente permitidos sem revalidar o acesso. Comparar conteúdo JSON validado, ignorando a ordem das propriedades, preservando a ordem das listas e os valores. Reuso de chave pelo mesmo cadastro com outro tipo, destino ou conteúdo resulta em `request_conflict`.
3. **Admitir uma vez.** Uma única autoridade registra atomicamente a operação e a admissão lógica por instância de origem, projeto, intenção e revisão. Dois clientes ou chaves diferentes para o mesmo conteúdo recuperam o estado permitido. Trocar o conteúdo sob a mesma revisão resulta em `intent_conflict`. A versão do cartão é uma pré-condição, separada do conteúdo. Mudança de origem ou cartão exige revalidação e jamais remapeamento silencioso.
4. **Após queda.** Consultar por intenção e revisão com novo `requestId`. Uma escrita incerta só pode ser repetida com a chave e conteúdo originais. Uma leitura em outro computador não reinicia a tarefa. Se a posse ou o efeito continuarem incertos, indicar `reconcile_required`. Não repetir chamadas a provedores nem liberar custo reservado por inferência. A inexistência de arquivos no segundo computador não prova ausência de trabalho.
5. **Autorização externa ao contrato.** Registrar a intenção, responder, mover um cartão ou receber um estado nunca concede execução. Investigar, planejar e construir dependem da autorização vigente no motor para revisão, escopo, tempo e orçamento. Mudança de objetivo ou ampliação de limites volta ao responsável. Aceitar, integrar e publicar são atos separados. Uma nova tentativa exige autorização própria.

## 4. Decisões que sobrevivem à desconexão

- Em `awaiting_decision`, publicar a pergunta, descoberta, opções, consequências, recomendação e o que pode continuar. Os IDs das decisões de origem são únicos na lista. O ID de uma pergunta identifica uma única pergunta na revisão. IDs de opções são únicos dentro dela e a recomendação pertence ao conjunto.
- `decision.answer` exige escolha explícita de **uma pessoa autenticada e habilitada**. Um bot pode transportar uma escolha verificável da pessoa por um canal autorizado. Uma chamada autenticada apenas como bot, o texto de uma recomendação ou um campo de autoria autodeclarada não bastam. Verificar no momento da gravação o retrato de origem, versões do cartão, intenção e estado, pergunta em aberto e opção. Guardar a atribuição na trilha privada.
- Registrar apenas uma escolha por intenção, revisão e decisão, mesmo com duas pessoas concorrentes. A confirmação de sucesso inclui `answer: {decisionId, optionId}`. Uma repetição exata admitida recupera a escolha. Uma escolha concorrente não substitui a anterior e recebe conflito ou decisão encerrada.
- Sem confirmação, usar `mission.get` com `payload.decisionId`. Se respondida e a leitura estiver autorizada, devolver a escolha exata em `answer`, inclusive com uma pergunta posterior em `decision`. Se aberta, devolver a própria pergunta. Se encerrada sem escolha, devolver `decision_closed`. Não inferir escolha do resumo. Uma consulta vazia não inclui `answer`. Não mostrar a mesma pergunta como aberta e respondida.
- `nextActions` é orientação para quem consulta. Conferir autorização e versões novamente antes de cada ação. Incerteza permite somente inspeção, espera ou reconciliação. Se o acesso mudar, limitar ou suspender a projeção. O cartão nunca recebe credenciais, caminhos locais, conversas privadas, logs brutos ou autorização executável. Referências de evidência são opacas e sujeitas à permissão vigente.

## 5. Recibos e custo

Os critérios `success` recebem IDs `C1` até `Cn` na ordem congelada da revisão. O par `(id, environment)` é único no recibo. Um mesmo critério pode ter provas em Linux e Windows. Usar identificadores estáveis do ambiente, vinculados à matriz de verificações obrigatórias do plano autorizado. Resultados `passed` e `failed` exigem referência de evidência. A autoridade confirma o vínculo real entre prova, revisão, tentativa, plano, base e candidato. Alterações pertinentes invalidam provas anteriores. Compilação cruzada não comprova execução nativa.

`completed` exige cobertura de todos os critérios e ambientes obrigatórios, provas válidas e aprovadas, nenhuma duplicata, nenhum resultado pendente, ausente, vencido ou falho e nenhuma lacuna obrigatória. Se a matriz for desconhecida, não concluir. Limites da v1 são 32 critérios e 64 pares por recibo. Nunca truncar evidências para declarar conclusão. O resultado de `investigate` é `study`, de `plan` é `plan` e de `build` é `code`. Apenas código inclui o retrato Git. Em `isolated`, o SHA integrado é o da branch de entrega. `completed` não implica aceite humano, avanço da base, release ou deploy.

`cost` soma a **revisão inteira**, inclusive tentativas rejeitadas. USD em milionésimos inteiros. `known` admite zero confirmado, `partial` informa a parcela conhecida e a lacuna, `unknown` informa somente o motivo. Nunca converter esse agregado no preço de uma tentativa ou somar novamente totais cumulativos.

## 6. Erros e ponte existente

| retry | Códigos | Tratamento |
| --- | --- | --- |
| `never` | `invalid_request`, `unsupported_version`, `forbidden`, `not_found`, `request_conflict` | Encerrar a repetição automática. Ausência ou recusa não dá permissão para criar outra missão. |
| `read_first` | `intent_conflict`, `stale_card`, `stale_revision`, `stale_state`, `decision_closed` | Atualizar as fontes e consultar a versão e a decisão antes de propor outra ação. |
| `backoff` | `unavailable` | Aguardar com limite. Na incerteza de escrita, consultar primeiro e preservar a chave original. |

**Publicação legada.** Somente quando houver decisão de submeter para revisão humana, revalidar o retrato, a atribuição e o acesso. Usar `maracuja_submit` com `id`, `version`, `text` de 1 a 800 caracteres e `requestId` novo e exclusivo dessa entrega, persistido antes de enviar. Só o bot autorizado e atribuído em `working` pode submeter. A ação move o cartão para `review`. Repetição da mesma publicação preserva a chave e conteúdo. Campos opcionais só se a versão do destino os admitir. `costUsd` exige custo conhecido daquela tentativa. Não embutir comando JSON no texto nem converter cada atualização em publicação.

## 7. Conferência local

Requer Python 3.10+ e `jsonschema` 4.19 ou compatível. A partir da pasta extraída, execute `python3 -B validar.py`. Para conferir uma mensagem, use `python3 -B validar.py exemplos/10-resposta-recuperada.json`. A conferência individual cobre estrutura e regras internas. O ensaio completo adiciona correlação, pré-condições simuladas e a matriz de provas externa do caso.

| Exemplos | Leitura |
| --- | --- |
| 01–02 | Admissão e confirmação sem executar. |
| 03–04, 05–06 | Consulta após autorização independente, escolha humana e recibo ainda incompleto. |
| 07–08 | Respostas avulsas de conflito e efeito incerto. |
| 09–10 | Recuperação da escolha 16 mesmo com a pergunta 17 em aberto. |
| 11–12 | Conclusão após resolver a pergunta 17 e verificar os dois ambientes. |
| 13–14, 15 | Consulta alternativa enquanto a pergunta 16 ainda estava aberta e exemplo de revisão substituída. |

**Ensaios necessários nas implementações.** Concorrência com clientes diferentes, queda antes e depois da gravação, reconciliação sem segunda cobrança, rotação e recriação de bot, revogação durante consulta, regra alterada com cartão estável, validação real de evidências e entrega legada única. O pacote offline não comprova essas propriedades operacionais.
