import { advance, columns, fromMessage } from './flow.mjs'

const $ = selector => document.querySelector(selector)
function el(tag, text = '', className = '') {
  const node = document.createElement(tag)
  node.textContent = text
  node.className = className
  return node
}
function button(label, action, style) {
  const node = el('button', label, style)
  node.onclick = action
  return node
}

const messages = []
const tasks = []
let pendingOnly = false
const dialog = $('dialog')
const input = $('#send textarea')

function post(text, bot = false) {
  const message = { id: messages.length + 1, text, bot }
  messages.push(message)
  return message
}
function seed(title, status, note) {
  let task = fromMessage(post(title), tasks)
  if (status !== 'queued') task = advance(task, 'start', 'human')
  if (note) task = advance(task, 'submit', 'agent', note)
  if (status === 'done') task = advance(task, 'approve', 'human')
  tasks.push(task)
}

seed('Definir as cores dos agentes', 'done', 'Violeta para agentes e verde para entregas concluídas.')
seed('Mapear os eventos do GitHub', 'queued')
seed('Criar o filtro de pendências', 'running')
seed('Revisar o texto de boas-vindas', 'review', 'Sugestão de abertura — “O que vamos construir juntos hoje?”')
post('Deixei uma sugestão no MAR-4. Pode revisar?', true)
post('Documentar o fluxo de aprovação')

function renderMessages() {
  const list = $('#messages')
  const atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 30
  list.replaceChildren()
  for (const message of messages) {
    const item = el('article')
    const author = el('div', '', 'byline')
    author.append(message.bot ? el('span', '✦', 'avatar bot-icon') : el('span', 'RP', 'avatar'),
      el('strong', message.bot ? 'Atlas' : 'Ricardo Prins'))
    if (message.bot) author.append(el('small', 'Agente simulado', 'bot'))
    item.append(author, el('p', message.text))
    const task = tasks.find(t => t.source === message.id)
    if (task) item.append(button('↗ ' + task.id, () => openTask(task.id)))
    else if (!message.bot) item.append(button('＋ Criar tarefa', () => create(message)))
    list.append(item)
  }
  if (atEnd) list.scrollTop = list.scrollHeight
}

function renderBoard() {
  const count = status => tasks.filter(t => t.status === status).length
  $('#summary').textContent = count('done') + ' de ' + tasks.length + ' concluídas'
  $('#all').setAttribute('aria-pressed', String(!pendingOnly))
  $('#pending').setAttribute('aria-pressed', String(pendingOnly))
  $('#board').replaceChildren()
  for (const [status, name] of Object.entries(columns)) {
    if (pendingOnly && status !== 'review') continue
    const section = el('section', '', status)
    const heading = el('h3', name)
    heading.append(el('small', count(status)))
    section.append(heading)
    if (!count(status)) section.append(el('small', 'Sem tarefas'))
    for (const task of tasks.filter(t => t.status === status)) {
      const card = button('', () => openTask(task.id), 'card')
      const label = task.attempt ? 'Atlas · tentativa ' + task.attempt : 'Atlas'
      card.append(el('code', task.id), el('b', task.title), el('small', label, 'bot'))
      section.append(card)
    }
    $('#board').append(section)
  }
}

function create(message) {
  const task = fromMessage(message, tasks)
  tasks.push(task)
  pendingOnly = false
  renderMessages()
  renderBoard()
  openTask(task.id)
}

const actions = {
  start: 'Ricardo iniciou uma execução com Atlas',
  submit: 'Atlas enviou uma proposta',
  approve: 'Ricardo aprovou a entrega',
  revise: 'Ricardo pediu ajustes',
}

function openTask(id) {
  const index = tasks.findIndex(t => t.id === id)
  const task = tasks[index]
  $('#tag').textContent = task.id + ' / ' + columns[task.status]
  $('#title').textContent = task.title
  const detail = $('#detail')
  detail.replaceChildren(el('small', 'Origem · #engenharia · mensagem ' + task.source))
  for (const event of task.history) {
    detail.append(el('p', actions[event.action] + ' · ' + event.attempt))
    if (event.note) detail.append(el('p', event.note, 'bot'))
  }
  const buttons = el('div', '', 'bar')
  function apply(action, note) {
    const actor = action === 'submit' ? 'agent' : 'human'
    tasks[index] = advance(task, action, actor, note)
    if (action === 'submit') {
      post('Proposta disponível para revisão em ' + id + '.', true)
      renderMessages()
    }
    renderBoard()
    if (action === 'approve' || action === 'revise') {
      pendingOnly = false
      renderBoard()
      dialog.close()
    } else openTask(id)
  }
  if (task.status === 'queued') {
    detail.append(el('p', 'Atlas é um agente de demonstração. Nenhuma ferramenta externa será acionada.'))
    buttons.append(button('Iniciar com Atlas', () => apply('start'), 'primary'))
  } else if (task.status === 'running') {
    const note = el('textarea')
    note.setAttribute('aria-label', 'Proposta simulada de Atlas')
    note.value = 'Plano de teste — verificar o fluxo principal, o estado vazio e um caso de erro.'
    detail.append(el('p', 'Edite a resposta simulada de Atlas para testar a revisão.'), note)
    buttons.append(button('Simular entrega', () => {
      if (!note.value.trim()) return note.focus()
      apply('submit', note.value)
    }, 'primary'))
  } else if (task.status === 'review') {
    const note = el('textarea')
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
}

$('#close').onclick = () => dialog.close()
$('#all').onclick = () => { pendingOnly = false; renderBoard() }
$('#pending').onclick = () => { pendingOnly = true; renderBoard() }
$('#new').onclick = () => {
  $('#tag').textContent = 'NOVA TAREFA / #engenharia'
  $('#title').textContent = 'O que precisa ser feito?'
  const title = el('textarea')
  title.setAttribute('aria-label', 'Título da tarefa')
  title.maxLength = 300
  const bar = el('div', '', 'bar')
  bar.append(button('Publicar e criar tarefa', () => {
    if (!title.value.trim()) return title.focus()
    create(post(title.value.trim()))
    $('#messages').scrollTop = $('#messages').scrollHeight
  }, 'primary'))
  $('#detail').replaceChildren(title, bar)
  dialog.showModal()
  title.focus()
}
$('#send').onsubmit = e => {
  e.preventDefault()
  if (!input.value.trim()) return
  post(input.value.trim())
  input.value = ''
  renderMessages()
  $('#messages').scrollTop = $('#messages').scrollHeight
}
input.onkeydown = e => {
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
    e.preventDefault()
    $('#send').requestSubmit()
  }
}

renderMessages()
renderBoard()
