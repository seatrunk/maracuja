export const columns = {
  queued: 'A fazer',
  running: 'Em execução',
  review: 'Em revisão',
  done: 'Concluído',
}

const transitions = {
  queued:  { start: ['human', 'running'] },
  running: { submit: ['agent', 'review'] },
  review:  { approve: ['human', 'done'], revise: ['human', 'queued'] },
}

// Pure demonstration model. In production, the server derives actor and membership.
export function fromMessage(message, tasks) {
  const title = message.text.trim()
  if (!title || !message.id) throw new Error('Mensagem inválida')
  if (tasks.some(t => t.source === message.id)) throw new Error('Mensagem já vinculada')
  return {
    id: 'MAR-' + (1 + Math.max(0, ...tasks.map(t => Number(t.id.slice(4))))),
    source: message.id, title, status: 'queued', attempt: 0, history: [],
  }
}

export function advance(task, action, actor, note = '') {
  const rule = transitions[task.status]?.[action]
  if (!Array.isArray(rule) || rule[0] !== actor) throw new Error('Transição inválida')
  if (['submit', 'revise'].includes(action) && !note.trim()) throw new Error('Falta contexto')
  const attempt = task.attempt + Number(action === 'start')
  const event = { action, actor, attempt, note: note.trim() }
  return { ...task, status: rule[1], attempt, history: [...task.history, event] }
}
