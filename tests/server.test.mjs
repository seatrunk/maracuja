import test from 'node:test'
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { createApp } from '../server.mjs'

async function start(t, options = {}) {
  const server = createApp({ delay: 20, ...options })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const url = 'http://127.0.0.1:' + server.address().port
  const close = async () => {
    if (!server.listening) return
    const closed = once(server, 'close')
    server.close()
    server.closeAllConnections()
    await closed
  }
  t.after(close)
  const get = async () => (await fetch(url + '/api/state')).json()
  const send = async (data, status = 200, headers = {}) => {
    const r = await fetch(url + '/api/commands', {
      method: 'POST', headers: { 'content-type': 'application/json', ...headers },
      body: JSON.stringify(data),
    })
    const body = await r.json()
    assert.equal(r.status, status, JSON.stringify(body))
    return body
  }
  const review = async () => {
    for (let i = 0; i < 100; i++) {
      const task = (await get()).tasks[0]
      if (task.status === 'review') return task
      await wait(10)
    }
    assert.fail('Tempo esgotado esperando o Atlas')
  }
  return { url, get, send, close, review }
}

test('a aplicação serve somente os assets previstos e valida comandos', async t => {
  const { url, get, send } = await start(t)
  for (const path of ['/', '/style.css', '/app.mjs', '/flow.mjs']) {
    assert.equal((await fetch(url + path)).status, 200)
  }
  for (const path of ['/data/maracuja.sqlite', '/server.mjs', '/.env']) {
    assert.equal((await fetch(url + path)).status, 404)
  }
  await send({ action: 'message', text: ' ' }, 400)
  await send({ action: 'message', text: 'x'.repeat(9000) }, 413)
  await send({ action: 'create', source: 42 }, 404)
  await send({ action: 'submit' }, 400)
  await send({ action: 'approve', actor: 'human' }, 400)
  await send({ action: 'message', text: 'Oi' }, 403, { origin: 'https://example.org' })
  await send({}, 415, { 'content-type': 'text/plain' })
  assert.equal((await get()).revision, 0)
})

test('dois clientes convertem uma mensagem na mesma tarefa e acompanham o canal', { timeout: 5000 }, async t => {
  const { url, send, get } = await start(t)
  const streams = await Promise.all([1, 2].map(async () => {
    const r = await fetch(url + '/api/events')
    const reader = r.body.pipeThrough(new TextDecoderStream()).getReader()
    t.after(() => reader.cancel())
    let buffer = ''
    return async () => {
      while (!buffer.includes('\n\n')) {
        const chunk = await reader.read()
        assert.ok(!chunk.done)
        buffer += chunk.value
      }
      const end = buffer.indexOf('\n\n')
      const state = JSON.parse(buffer.slice(6, end))
      buffer = buffer.slice(end + 2)
      return state
    }
  }))
  for (const next of streams) assert.equal((await next()).revision, 0)
  await send({ action: 'message', text: 'Testar integrações' })
  for (const next of streams) assert.equal((await next()).messages[0].text, 'Testar integrações')
  const results = await Promise.all([1, 2].map(() => send({ action: 'create', source: 1 })))
  assert.equal(results[0].id, results[1].id)
  assert.equal((await get()).tasks.length, 1)
})

test('versão antiga não aprova a nova tentativa e ajustes ficam no histórico', async t => {
  const { send, review, get } = await start(t)
  const { id } = await send({ action: 'create', text: 'Criar API' })
  await send({ action: 'approve', id, version: 0 }, 409)
  await send({ action: 'start', id, version: 0 })
  assert.match((await review()).history[1].note, /requisição/)
  await send({ action: 'revise', id, version: 2, text: '  ' }, 400)
  await send({ action: 'revise', id, version: 2, text: 'Incluir erro 403' })
  await send({ action: 'start', id, version: 3 })
  assert.match((await review()).history[4].note, /Incluir erro 403/)
  await send({ action: 'approve', id, version: 2 }, 409)
  await send({ action: 'approve', id, version: 5 })
  await send({ action: 'message', text: '@atlas resumo' })
  const state = await get()
  assert.match(state.messages.at(-1).text, /Concluídas — 1/)
  assert.equal(state.tasks[0].attempt, 2)
})

test('reinício mantém os dados e retoma uma execução interrompida uma única vez', async t => {
  const dir = mkdtempSync(join(tmpdir(), 'maracuja-'))
  const path = join(dir, 'test.sqlite')
  try {
    const a = await start(t, { path, delay: 60000 })
    const { id } = await a.send({ action: 'create', text: 'Verificar reinício' })
    await a.send({ action: 'start', id, version: 0 })
    await a.close()
    const b = await start(t, { path, seed: true })
    assert.equal((await b.review()).attempt, 1)
    await b.send({ action: 'approve', id, version: 2 })
    await b.close()
    const c = await start(t, { path, seed: true })
    const state = await c.get()
    assert.equal(state.messages.length, 2)
    assert.equal(state.tasks.length, 1)
    assert.equal(state.tasks[0].status, 'done')
    assert.equal(state.tasks[0].history.length, 3)
    await c.close()
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
