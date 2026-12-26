"""Run with Python Playwright and Chromium after cargo build --release."""
import os
from pathlib import Path
import subprocess
import tempfile
import http.server
import threading
from api import Provider
from playwright.sync_api import sync_playwright, expect


def run(browser, url, width):
    errors = []
    ctx = browser.new_context(viewport={"width":width, "height":850})
    p = ctx.new_page()
    p.set_default_timeout(5000)
    p.on('pageerror', lambda e: errors.append(str(e)))
    p.goto(url)
    p.fill('#username','Ricardo')
    p.fill('#password','test-account-only')
    p.click('#enter')
    expect(p.locator('.card')).to_have_count(8)
    assert p.evaluate("document.querySelector('#page').scrollWidth <= document.querySelector('#page').clientWidth")
    def menu(selector):
        if width <= 860:
            p.click('#menu')
        p.click(selector)

    menu('#invite')
    invite=p.locator('#detail input').input_value()
    p.click('#close')
    member=browser.new_context()
    q=member.new_page()
    q.set_default_timeout(5000)
    q.goto(url)
    q.click('#join')
    q.fill('#username','Lia')
    q.fill('#password','test-member-only')
    q.fill('#code',invite)
    q.click('#enter')
    expect(q.locator('#role')).to_have_text('Membro')
    assert not q.locator('#invite').is_visible()
    menu('[data-view=chat]')
    p.fill('#send textarea','Revisar API <img src=x>')
    p.press('#send textarea','Enter')
    p.locator('article').filter(has_text='Revisar API').get_by_role('button').click()
    expect(q.locator('.card')).to_have_count(9)
    assert p.locator('img').count()==0
    def click(name):
        p.get_by_role('button',name=name,exact=True).click()
    click('Iniciar com Atlas')
    p.fill('#detail textarea','Rever caso 403')
    click('Pedir ajustes')
    expect(p.locator('dialog')).not_to_be_visible()
    menu('[data-view=board]')
    p.fill('#search','Revisar API')
    expect(p.locator('.card')).to_have_count(1)
    p.click('.card')
    click('Iniciar com Atlas')
    expect(p.locator('dialog')).to_contain_text('Validar o ajuste solicitado')
    click('Aprovar')
    expect(q.locator('.done .card')).to_have_count(3)
    p.reload()
    expect(p.locator('.done .card')).to_have_count(3)
    p.click('#new')
    p.fill('#detail textarea','Tarefa manual')
    click('Publicar e criar tarefa')
    click('Assumir tarefa')
    expect(p.locator('.working .card')).to_have_count(3)
    p.click('#list')
    p.locator('.card').filter(has_text='Tarefa manual').click()
    click('Concluir tarefa')
    expect(p.locator('.done .card')).to_have_count(4)
    menu('[data-view=agents]')
    expect(p.locator('#settings')).to_contain_text('OpenBot')
    for name,label in [("OpenBot","Editor"),("GrokBot","Grok · ocupado")]:
        p.get_by_role("button",name="Testar conexão com "+name,exact=True).click()
        expect(p.locator("#settings")).to_contain_text("Agente autorizado · "+label)
    assert p.evaluate("document.querySelector('#page').scrollWidth <= document.querySelector('#page').clientWidth")
    click("Conectar bot")
    p.fill('input[aria-label="Identificador do bot"]','especialista')
    p.get_by_role('checkbox').check()
    click("Gerar chave")
    expect(p.locator('#detail-title')).to_have_text('Conectar @especialista')
    assert p.locator('.copyLine input').last.input_value().startswith("Bearer mar_")
    click("Concluir")
    expect(p.locator('.botRow')).to_contain_text('Canal e quadro')
    assert p.evaluate("document.querySelector('#page').scrollWidth <= document.querySelector('#page').clientWidth")
    p.locator('.botRow button').first.click()
    expect(p.locator("#send textarea")).to_have_value('@especialista ')
    menu('[data-view=agents]')
    click('Vincular')
    click('Revogar acesso')
    click('Confirmar')
    expect(p.locator('.botRow')).to_have_count(0)
    menu('#exit')
    expect(p.locator('#username')).to_be_visible()
    assert not errors, errors
    member.close()
    ctx.close()
    print('OK',width)


with http.server.ThreadingHTTPServer(("127.0.0.1",0),Provider) as mock, sync_playwright() as pw:
    mock.calls=[]
    threading.Thread(target=mock.serve_forever,daemon=True).start()
    browser=pw.chromium.launch(executable_path=os.environ.get("CHROME"),args=['--disable-gpu'])
    for width in [1440,820,390]:
        with tempfile.TemporaryDirectory() as d:
            env=dict(os.environ, PORT="0", MARACUJA_DATA=d, MARACUJA_EMPTY="0",
                     OPENBOT_MCP_URL=f"http://127.0.0.1:{mock.server_port}/v1/mcp/team",
                     OPENBOT_MCP_KEY="test-provider",OPENBOT_MCP_AGENT_ID="agent-editor",GROK_OPENBOT_AGENT_ID="agent-grok")
            server=subprocess.Popen([str(Path("target/release/maracuja"))],env=env,text=True,stdout=subprocess.PIPE)
            try:
                run(browser,server.stdout.readline().strip().split()[-1],width)
            finally:
                server.terminate()
                server.wait()
    browser.close()
    mock.shutdown()
    assert all(name=="list_agents" for name,_ in mock.calls)
