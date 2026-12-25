import { columns } from './flow.mjs'

const $ = selector => document.querySelector(selector)
const dialog = $('dialog')
const input = $('#send textarea')
const clock = new Intl.DateTimeFormat('pt-BR', { hour: '2-digit', minute: '2-digit' })
let state = { revision: -1, messages: [], tasks: [] }
let pendingOnly = false
let selected = null
let busy = false

function el(tag, text = '', className = '') {
  const node = document.createElement(tag)
  node.textContent = text
  node.className = className
  return node
}

function replace(node, ...children) {
  node.textContent = ''
  node.append(...children)
}

function button(label, action, style) {
  const node = el('button', label, style)
  node.onclick = action
  return node
}

function sync(next) {
  if (next.revision <= state.revision) return
  const before = state.tasks.find(t => t.id === selected)
  const changed = next.tasks.find(t => t.id === selected)
  const updateMessages = state.revision < 0 || next.messages.length !== state.messages.length ||
    next.tasks.length !== state.tasks.length
  state = next
  if (updateMessages) renderMessages()
  renderBoard()
  if (dialog.open && changed && before?.history.length !== changed.history.length) openTask(selected)
}

const events = new EventSource('/api/events')
events.onmessage = event => {
  $('.demo').textContent = 'Local · conectado'
  $('.demo').classList.add('online')
  sync(JSON.parse(event.data))
}
events.onerror = () => {
  $('.demo').textContent = 'Reconectando…'
  $('.demo').classList.remove('online')
}

async function command(data, done) {
  if (busy) return
  busy = true
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), 10000)
  $('#error').hidden = true
  try {
    const response = await fetch('/api/commands', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(data),
      signal: controller.signal,
    })
    const result = await response.json()
    if (!response.ok) throw new Error(result.error)
    sync(result.state)
    done?.(result.id)
  } catch (error) {
    const message = error instanceof TypeError || error.name === 'AbortError'
      ? 'Falha de conexão. Confira se a alteração foi salva antes de repetir.' : error.message
    if (dialog.open) $('#detail').prepend(el('p', message, 'warning'))
    else {
      $('#error').textContent = message
      $('#error').hidden = false
    }
  } finally {
    clearTimeout(timer)
    busy = false
  }
}

function renderMessages() {
  const list = $('#messages')
  const atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 30
  const linked = new Map(state.tasks.map(t => [t.source, t.id]))
  const fragment = document.createDocumentFragment()
  for (const message of state.messages) {
    const item = el('article')
    const author = el('div', '', 'byline')
    author.append(message.bot ? el('span', '✦', 'avatar bot-icon') : el('span', 'RP', 'avatar'),
      el('strong', message.bot ? 'Atlas' : 'Ricardo Prins'))
    if (message.bot) author.append(el('small', 'Bot local', 'bot'))
    author.append(el('time', clock.format(message.created)))
    item.append(author, el('p', message.text))
    const id = message.related || linked.get(message.id)
    if (id) item.append(button('↗ ' + id, () => openTask(id)))
    else if (!message.bot) item.append(button('＋ Criar tarefa', () => create({ source: message.id })))
    fragment.append(item)
  }
  replace(list, fragment)
  if (atEnd) list.scrollTop = list.scrollHeight
}

function renderBoard() {
  const tasks = state.tasks
  const count = status => tasks.filter(t => t.status === status).length
  $('#summary').textContent = count('done') + ' de ' + tasks.length + ' concluídas'
  $('#all').setAttribute('aria-pressed', String(!pendingOnly))
  $('#pending').setAttribute('aria-pressed', String(pendingOnly))
  replace($('#board'))
  for (const [status, name] of Object.entries(columns)) {
    if (pendingOnly && status !== 'review') continue
    const section = el('section', '', status)
    const heading = el('h3', name)
    heading.append(el('small', count(status)))
    section.append(heading)
    if (!count(status)) section.append(el('small', 'Sem tarefas'))
    for (const task of tasks.filter(t => t.status === status)) {
      const card = button('', () => openTask(task.id), 'card')
      const label = task.attempt ? 'Atlas · tentativa ' + task.attempt : 'Ricardo'
      card.append(el('code', task.id), el('b', task.title), el('small', label, task.attempt ? 'bot' : 'human'))
      section.append(card)
    }
    $('#board').append(section)
  }
}

function create(fields) {
  command({ action: 'create', ...fields }, id => {
    pendingOnly = false
    renderBoard()
    openTask(id)
    $('#messages').scrollTop = $('#messages').scrollHeight
  })
}

const actions = {
  start: 'Ricardo solicitou um plano ao Atlas',
  submit: 'Atlas propôs um plano de trabalho',
  approve: 'Ricardo aprovou o plano',
  revise: 'Ricardo pediu ajustes',
  complete: 'Ricardo concluiu a tarefa',
}

function openTask(id) {
  const task = state.tasks.find(t => t.id === id)
  selected = id
  $('#tag').textContent = task.id + ' / ' + columns[task.status]
  $('#title').textContent = task.title
  const detail = $('#detail')
  replace(detail, el('small', 'Origem · #engenharia · mensagem ' + task.source))
  for (const event of task.history) {
    detail.append(el('p', actions[event.action] + (event.attempt ? ' · ' + event.attempt : '')))
    if (event.note) detail.append(el('p', event.note, 'bot'))
  }
  const buttons = el('div', '', 'bar')
  function apply(action, text) {
    command({ id, action, text, version: task.history.length }, () => {
      if (action !== 'start' && selected === id) dialog.close()
    })
  }
  if (task.status === 'queued') {
    detail.append(el('p', 'O Atlas monta um plano por regras locais. Aprovar o plano encerra este cartão.'))
    buttons.append(button('Concluir manualmente', () => apply('complete')),
      button('Iniciar com Atlas', () => apply('start'), 'primary'))
  } else if (task.status === 'running') {
    detail.append(el('p', 'Atlas está preparando o plano…', 'bot'))
  } else if (task.status === 'review') {
    const note = el('textarea')
    note.maxLength = 800
    note.placeholder = 'Que ajustes você quer pedir?'
    note.setAttribute('aria-label', 'Ajustes solicitados')
    note.oninput = () => note.setCustomValidity('')
    detail.append(note)
    buttons.append(button('Pedir ajustes', () => {
      if (!note.value.trim()) {
        note.setCustomValidity('Descreva os ajustes necessários.')
        return note.reportValidity()
      }
      apply('revise', note.value)
    }), button('Aprovar', () => apply('approve'), 'primary'))
  }
  detail.append(buttons)
  if (!dialog.open) dialog.showModal()
  dialog.scrollTop = dialog.scrollHeight
}

$('#close').onclick = () => dialog.close()
$('#all').onclick = () => { pendingOnly = false; renderBoard() }
$('#pending').onclick = () => { pendingOnly = true; renderBoard() }
$('#new').onclick = () => {
  selected = null
  $('#tag').textContent = 'NOVA TAREFA / #engenharia'
  $('#title').textContent = 'O que precisa ser feito?'
  const title = el('textarea')
  title.setAttribute('aria-label', 'Título da tarefa')
  title.maxLength = 300
  const bar = el('div', '', 'bar')
  bar.append(button('Publicar e criar tarefa', () => {
    if (!title.value.trim()) return title.focus()
    create({ text: title.value.trim() })
  }, 'primary'))
  replace($('#detail'), title, bar)
  dialog.showModal()
  title.focus()
}
$('#send').onsubmit = e => {
  e.preventDefault()
  const text = input.value
  if (!text.trim()) return
  command({ action: 'message', text }, () => {
    if (input.value === text) input.value = ''
    $('#messages').scrollTop = $('#messages').scrollHeight
  })
}
input.onkeydown = e => {
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
    e.preventDefault()
    $('#send').requestSubmit()
  }
}
