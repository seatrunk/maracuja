// Deterministic local agent. It has no network or tool access.
export function plan(task) {
  const text = task.title.toLowerCase()
  let checks = ['Definir um resultado observável', 'Registrar um exemplo antes e depois']
  if (/teste|erro|bug|falha/.test(text)) {
    checks = ['Reproduzir o problema com a menor entrada possível', 'Criar um teste de regressão que falhe antes da correção']
  } else if (/tela|interface|botão|layout|design|cor(es)?\b/.test(text)) {
    checks = ['Conferir o layout em 390 e 1440 px', 'Testar navegação por teclado, foco e contraste']
  } else if (/api|github|integração|mcp/.test(text)) {
    checks = ['Escrever um exemplo de requisição e resposta', 'Testar permissão negada, timeout e repetição da chamada']
  } else if (/document|guia|readme/.test(text)) {
    checks = ['Listar pré-requisitos e incluir um exemplo completo', 'Repetir o passo a passo a partir de um ambiente limpo']
  }
  const revision = task.history.findLast(e => e.action === 'revise')
  if (revision) checks.unshift('Validar o ajuste solicitado — ' + revision.note)
  return checks.map((line, i) => (i + 1) + '. ' + line).join('\n')
}

export function summary(tasks) {
  const n = status => tasks.filter(t => t.status === status).length
  const pending = tasks.filter(t => t.status === 'review').map(t => t.id)
  return [
    'A fazer — ' + n('queued'),
    'Em execução — ' + n('running'),
    'Em revisão — ' + (pending.join(', ') || 'nenhuma'),
    'Concluídas — ' + n('done'),
  ].join('\n')
}
