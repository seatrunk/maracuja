const { chromium } = require('playwright')
const assert = require('node:assert/strict')
const { once } = require('node:events')

async function exercise(page, url, width) {
  const errors = []
  page.on('pageerror', error => errors.push(error))
  page.setDefaultTimeout(8000)
  await page.setViewportSize({ width, height: 850 })
  await page.goto(url)
  const click = name => page.getByRole('button', { name, exact: true }).click()
  const cards = page.locator('.card')
  await cards.nth(2).waitFor()
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
  const message = page.getByLabel('Mensagem', { exact: true })
  await message.fill('Relatório <img src=x>')
  await message.press('Enter')
  await page.locator('article').filter({ hasText: 'Relatório' }).first().getByRole('button').click()
  await click('Iniciar com Atlas')
  await click('Pedir ajustes')
  await page.getByLabel('Ajustes solicitados').fill('Incluir tempo')
  await click('Pedir ajustes')
  await page.locator('.queued .card').filter({ hasText: 'Relatório' }).click()
  await click('Iniciar com Atlas')
  await page.getByText(/Validar o ajuste solicitado — Incluir tempo/).waitFor()
  await click('Aprovar')
  await page.locator('.done .card').nth(1).waitFor()
  assert.equal(await page.locator('img').count(), 0)
  await click('Aguardando revisão')
  assert.equal(await cards.count(), 1)
  await click('＋ Nova tarefa')
  await page.getByLabel('Título da tarefa').fill('Novo')
  await click('Publicar e criar tarefa')
  await page.getByText('Concluir manualmente').waitFor()
  await click('Fechar')
  await message.fill('@atlas resumo')
  await message.press('Enter')
  await page.getByText(/Concluídas — 2/).waitFor()
  await page.reload()
  await cards.nth(4).waitFor()
  assert.equal(await cards.count(), 5)
  assert.deepEqual(errors, [])
  console.log('Passou em', width, 'px')
}

async function main() {
  const { createApp } = await import('../server.mjs')
  const browser = await chromium.launch({ channel: 'chrome' })
  try {
    for (const width of [1440, 390, 820]) {
      const server = createApp({ seed: true, delay: 50 })
      server.listen(0, '127.0.0.1')
      await once(server, 'listening')
      const page = await browser.newPage()
      try {
        await exercise(page, 'http://127.0.0.1:' + server.address().port, width)
      } finally {
        await page.close()
        server.close()
        server.closeAllConnections()
      }
    }
  } finally {
    await browser.close()
  }
}

main().catch(error => {
  console.error(error)
  process.exitCode = 1
})
