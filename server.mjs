import { createServer } from 'node:http'
import { mkdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { openStore, Problem } from './backend/store.mjs'

const assets = new Map([
  ['/', 'index.html', 'text/html'],
  ['/app.mjs', 'app.mjs', 'text/javascript'],
  ['/flow.mjs', 'flow.mjs', 'text/javascript'],
  ['/style.css', 'style.css', 'text/css'],
].map(([path, file, mime]) => [path, { mime, body: readFileSync(new URL('web/' + file, import.meta.url)) }]))

async function readCommand(req) {
  if (req.headers['content-type']?.split(';')[0] !== 'application/json') {
    throw new Problem(415, 'Envie JSON.')
  }
  const chunks = []
  let size = 0
  for await (const chunk of req) {
    size += chunk.length
    if (size > 8192) throw new Problem(413, 'Requisição muito grande.')
    chunks.push(chunk)
  }
  try {
    return JSON.parse(Buffer.concat(chunks).toString())
  } catch {
    throw new Problem(400, 'JSON inválido.')
  }
}

export function createApp({ path = ':memory:', seed = false, delay = 800 } = {}) {
  const store = openStore(path, seed)
  const clients = new Set()
  const timers = new Map()
  function publish() {
    if (!clients.size) return
    const event = 'data: ' + JSON.stringify(store.state()) + '\n\n'
    for (const client of clients) client.write(event)
  }
  function schedule() {
    for (const { id, attempt } of store.running()) {
      if (timers.has(id)) continue
      timers.set(id, setTimeout(() => {
        timers.delete(id)
        try {
          store.finish(id, attempt)
          publish()
        } catch (error) {
          console.error('Falha ao concluir', id, error.message)
        }
      }, delay))
    }
  }

  const server = createServer(async (req, res) => {
    const json = (status, body) => {
      res.writeHead(status, { 'content-type': 'application/json; charset=utf-8' })
      res.end(JSON.stringify(body))
    }
    res.setHeader('cache-control', 'no-store')
    res.setHeader('x-content-type-options', 'nosniff')
    res.setHeader('content-security-policy', "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'")
    try {
      const host = req.headers.host
      const port = req.socket.localPort
      const origin = req.headers.origin
      if (!['127.0.0.1:' + port, 'localhost:' + port].includes(host) ||
          (origin && origin !== 'http://' + host)) throw new Problem(403, 'Origem inválida.')
      if (req.method === 'GET') {
        const asset = assets.get(req.url)
        if (asset) {
          res.writeHead(200, { 'content-type': asset.mime + '; charset=utf-8' })
          return res.end(asset.body)
        }
        if (req.url === '/api/state') return json(200, store.state())
        if (req.url === '/api/events') {
          res.writeHead(200, { 'content-type': 'text/event-stream' })
          res.write('data: ' + JSON.stringify(store.state()) + '\n\n')
          clients.add(res)
          res.once('close', () => clients.delete(res))
          return
        }
      }
      if (req.method === 'POST' && req.url === '/api/commands') {
        const data = await readCommand(req)
        const id = store.command(data)
        if (data.action === 'start') schedule()
        publish()
        return json(200, { id, state: store.state() })
      }
      throw new Problem(404, 'Rota não encontrada.')
    } catch (error) {
      if (error instanceof Problem) return json(error.status, { error: error.message })
      console.error(error)
      json(500, { error: 'Não foi possível salvar.' })
    }
  })
  server.on('listening', schedule)
  server.on('close', () => {
    for (const timer of timers.values()) clearTimeout(timer)
    store.close()
  })
  return server
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const port = Number(process.env.PORT || 8713)
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error('PORT inválida')
  const dir = resolve(process.env.MARACUJA_DATA || 'data')
  mkdirSync(dir, { recursive: true, mode: 0o700 })
  const server = createApp({ path: resolve(dir, 'maracuja.sqlite'), seed: process.env.MARACUJA_EMPTY !== '1' })
  server.listen(port, '127.0.0.1', () => console.log('Maracujá em http://127.0.0.1:' + port))
}
