import test from 'node:test'
import assert from 'node:assert/strict'
import { fromMessage, advance } from '../prototypes/workspace/flow.mjs'

const message = { id: 'm1', text: '  Revisar o fluxo de convite  ' }
const task = fromMessage(message, [])
const running = advance(task, 'start', 'human')
const review = advance(running, 'submit', 'agent', 'Convite revisado')

test('mantém a origem e evita cartões duplicados', () => {
  assert.equal(task.source, message.id)
  assert.equal(task.title, message.text.trim())
  assert.throws(() => fromMessage(message, [task]), /vinculada/)
  assert.throws(() => fromMessage({ id: 'm2', text: ' ' }, []), /inválida/)
  assert.equal(fromMessage({ ...message, id: 'm2' }, [task]).id, 'MAR-2')
})

test('somente a aprovação humana conclui uma entrega', () => {
  assert.equal(task.status, 'queued')
  assert.equal(running.status, 'running')
  assert.equal(review.status, 'review')
  assert.throws(() => advance(review, 'approve', 'agent'), /inválida/)
  const done = advance(review, 'approve', 'human')
  assert.equal(done.status, 'done')
  assert.throws(() => advance(done, 'start', 'human'), /inválida/)
})

test('ajustes preservam o histórico e geram outra tentativa', () => {
  const revised = advance(review, 'revise', 'human', 'Incluir expiração')
  assert.equal(revised.status, 'queued')
  const retry = advance(revised, 'start', 'human')
  assert.equal(retry.attempt, 2)
  assert.equal(retry.history[2].note, 'Incluir expiração')
  assert.equal(retry.history[2].attempt, 1)
  assert.equal(review.history.length, 2)
})

test('rejeita atalhos, papéis incorretos e operações sem justificativa', () => {
  assert.throws(() => advance(task, 'approve', 'human'), /inválida/)
  assert.throws(() => advance(running, 'submit', 'human', 'ok'), /inválida/)
  assert.throws(() => advance(running, 'submit', 'agent', '  '), /contexto/)
  assert.throws(() => advance(review, 'revise', 'human'), /contexto/)
})
