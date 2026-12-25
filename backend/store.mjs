import { DatabaseSync } from 'node:sqlite'
import { advance, fromMessage } from '../web/flow.mjs'
import { plan, summary } from './atlas.mjs'

export class Problem extends Error {
  constructor(status, message) {
    super(message)
    this.status = status
  }
}

function checkText(value, max = 300) {
  if (typeof value !== 'string' || !value.trim() || value.length > max) {
    throw new Problem(400, 'Use de 1 a ' + max + ' caracteres.')
  }
  return value.trim()
}

export function openStore(path, seed) {
  const db = new DatabaseSync(path)
  db.exec(`
    PRAGMA foreign_keys = ON;
    PRAGMA busy_timeout = 3000;
    PRAGMA journal_mode = WAL;
    CREATE TABLE IF NOT EXISTS messages (
      id INTEGER PRIMARY KEY, text TEXT NOT NULL, bot INTEGER NOT NULL,
      created INTEGER NOT NULL, related TEXT
    );
    CREATE TABLE IF NOT EXISTS tasks (
      id TEXT PRIMARY KEY, source INTEGER UNIQUE NOT NULL REFERENCES messages(id),
      payload TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS meta (
      id INTEGER PRIMARY KEY CHECK(id = 1), revision INTEGER NOT NULL
    );
    INSERT OR IGNORE INTO meta VALUES (1, 0);
  `)
  const revision = () => db.prepare('SELECT revision FROM meta').get().revision
  const tasks = () => db.prepare('SELECT payload FROM tasks ORDER BY rowid').all().map(r => JSON.parse(r.payload))
  const get = id => {
    const row = db.prepare('SELECT payload FROM tasks WHERE id = ?').get(id)
    if (!row) throw new Problem(404, 'Tarefa não encontrada.')
    return JSON.parse(row.payload)
  }
  function post(text, bot = false, related = null) {
    const result = db.prepare('INSERT INTO messages(text, bot, created, related) VALUES (?, ?, ?, ?)')
      .run(text, Number(bot), Date.now(), related)
    return result.lastInsertRowid
  }

  function create(source) {
    if (!Number.isSafeInteger(source)) throw new Problem(400, 'Origem inválida.')
    const message = db.prepare('SELECT * FROM messages WHERE id = ? AND bot = 0').get(source)
    if (!message) throw new Problem(404, 'Mensagem de origem não encontrada.')
    const existing = db.prepare('SELECT id FROM tasks WHERE source = ?').get(source)
    if (existing) return existing.id
    const task = fromMessage(message, tasks())
    db.prepare('INSERT INTO tasks VALUES (?, ?, ?)').run(task.id, source, JSON.stringify(task))
    return task.id
  }

  function transition(task, action, note = '') {
    const actor = action === 'submit' ? 'agent' : 'human'
    let next
    try {
      next = advance(task, action, actor, note)
    } catch {
      throw new Problem(409, 'Essa ação não está disponível nesta etapa.')
    }
    db.prepare('UPDATE tasks SET payload = ? WHERE id = ?').run(JSON.stringify(next), task.id)
    if (action === 'submit') post('Preparei um plano para “' + task.title + '”. Pode revisar?', true, task.id)
    return next.id
  }

  function transaction(change) {
    db.exec('BEGIN IMMEDIATE')
    try {
      const id = change()
      db.exec('UPDATE meta SET revision = revision + 1; COMMIT')
      return id
    } catch (error) {
      db.exec('ROLLBACK')
      throw error
    }
  }

  function command(data) {
    if (!data || typeof data !== 'object' || 'actor' in data || 'bot' in data) {
      throw new Problem(400, 'Comando inválido.')
    }
    const { action, id, version, text, source } = data
    return transaction(() => {
      switch (action) {
        case 'message': {
          const content = checkText(text)
          post(content)
          if (/^@atlas\s+resumo$/i.test(content)) post(summary(tasks()), true)
          return null
        }
        case 'create': return create(source === undefined ? post(checkText(text)) : source)
        case 'start':
        case 'approve':
        case 'revise':
        case 'complete': {
          if (typeof id !== 'string') throw new Problem(400, 'Tarefa inválida.')
          const task = get(id)
          if (version !== task.history.length) throw new Problem(409, 'Tarefa alterada em outra janela. Reabra o cartão.')
          return transition(task, action, action === 'revise' ? checkText(text, 800) : '')
        }
        default: throw new Problem(400, 'Comando desconhecido.')
      }
    })
  }

  if (seed && revision() === 0) transaction(() => {
    const sample = (title, actions) => {
      const id = create(post(title))
      for (const action of actions) {
        const task = get(id)
        transition(task, action, action === 'submit' ? plan(task) : '')
      }
    }
    sample('Definir as cores dos agentes', ['complete'])
    sample('Mapear os eventos do GitHub', [])
    sample('Revisar o texto de boas-vindas', ['start', 'submit'])
    post('Documentar o fluxo de aprovação')
  })

  return {
    command,
    state: () => ({
      revision: revision(),
      messages: db.prepare('SELECT * FROM messages ORDER BY id').all(),
      tasks: tasks(),
    }),
    running: () => tasks().filter(t => t.status === 'running'),
    finish: (id, attempt) => transaction(() => {
      const task = get(id)
      if (task.attempt !== attempt || task.status !== 'running') throw new Problem(409, 'Tentativa encerrada.')
      return transition(task, 'submit', plan(task))
    }),
    close: () => db.close(),
  }
}
