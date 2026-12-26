"""Run with Python Playwright and Chromium after cargo build --release."""
import os
import json
import urllib.request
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
    if width==1440:
        for filename, mime in (("favicon.svg","image/svg+xml"),("favicon.ico","image/x-icon")):
            link=p.locator(f'link[rel="icon"][href="/{filename}"]')
            expect(link).to_have_count(1)
            response=ctx.request.get(url+"/"+filename)
            assert response.ok and response.headers["content-type"]==mime
            assert response.body()==Path("web",filename).read_bytes()
            link.evaluate("async link => { const img = new Image(); img.src = link.href; await img.decode() }")
        assert ctx.request.get(url+"/api/session").headers["cache-control"]=="no-store"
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
    expect(p.locator('#team .teamLine')).to_have_count(2)
    expect(p.locator('#team')).to_contain_text('Lia')
    expect(p.locator('#team')).not_to_contain_text('Atlas')
    q.locator('.queued .card').first.click()
    expect(q.locator('dialog select')).to_have_count(0)
    q.click('#close')
    menu('[data-view=chat]')
    box=p.locator('#send textarea')
    result=p.locator('#commandResult')
    before=p.locator('#messages article').count()
    box.fill('/')
    expect(p.locator('#suggestions [role=option]')).to_have_count(4)
    box.press('ArrowDown')
    box.press('Enter')
    expect(result.locator('.shortcutHead')).to_contain_text('/resumo')
    expect(result.locator('.done strong')).to_have_text('2')
    expect(result.locator('.queued strong')).to_have_text('3')
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/summary-'+str(width)+'.png')
    box.fill('/pendências')
    box.press('Enter')
    expect(result.locator('.shortcutRow')).to_have_count(6)
    result.locator('.shortcutRow').first.click()
    expect(p.locator('dialog')).to_be_visible()
    p.click('#close')
    box.fill('Meu rascunho')
    p.click('#addCommand')
    expect(result.locator('.shortcutHead')).to_contain_text('/ajuda')
    result.locator('.shortcutRow').filter(has_text='/agentes').click()
    expect(result).to_contain_text('Nenhum bot')
    expect(box).to_have_value('Meu rascunho')
    p.get_by_role('button',name='Fechar resultado').click()
    expect(p.locator('#messages article')).to_have_count(before)
    p.fill('#send textarea','Revisar API <img src=x>')
    p.press('#send textarea','Enter')
    p.locator('article').filter(has_text='Revisar API').get_by_role('button',name='Criar tarefa').click()
    expect(q.locator('.card')).to_have_count(9)
    assert p.locator('img').count()==0
    def click(name):
        p.get_by_role('button',name=name,exact=True).click()
    p.select_option('select[aria-label="Agente"]','OpenBot')
    click('Iniciar com OpenBot')
    p.fill('#detail textarea','Rever caso 403')
    click('Pedir ajustes')
    expect(p.locator('dialog')).not_to_be_visible()
    menu('[data-view=board]')
    p.fill('#search','Revisar API')
    expect(p.locator('.card')).to_have_count(1)
    p.click('.card')
    p.select_option('select[aria-label="Agente"]','OpenBot')
    click('Iniciar com OpenBot')
    expect(p.locator('dialog')).to_contain_text('Rever caso 403')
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
    expect(p.locator('#settings')).not_to_contain_text('Atlas')
    for name,label in [("OpenBot","Editor"),("GrokBot","Grok · ocupado")]:
        p.get_by_role("button",name="Testar conexão com "+name,exact=True).click()
        expect(p.locator("#settings")).to_contain_text("Agente autorizado · "+label)
    assert p.evaluate("document.querySelector('#page').scrollWidth <= document.querySelector('#page').clientWidth")
    click("Conectar bot")
    display=p.get_by_label("Nome de exibição")
    handle=p.get_by_label("Identificador do bot")
    display.fill("Ultra PM")
    expect(handle).to_have_value("ultra-pm")
    display.fill("Gestão de Produto")
    expect(handle).to_have_value("gestao-de-produto")
    handle.fill("especialista")
    display.fill("Gestão de Projetos")
    expect(handle).to_have_value("especialista")
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/add-'+str(width)+'.png')
    p.get_by_role('checkbox').check()
    click("Gerar chave")
    expect(p.locator('#detail-title')).to_have_text('Conectar @especialista')
    key=p.locator('.copyLine input').last.input_value()
    assert key.startswith("Bearer mar_")
    def bot(tool,**params):
        data=json.dumps(dict(jsonrpc="2.0",id=1,method="tools/call",
                        params=dict(name="maracuja_"+tool,arguments=params))).encode()
        req=urllib.request.Request(url+"/mcp",data,{"Authorization":key,"Content-Type":"application/json"})
        with urllib.request.urlopen(req,timeout=3) as resp:
            return json.load(resp)["result"]["structuredContent"]
    expect(p.locator('#botContact')).to_contain_text('Aguardando')
    bot('inbox')
    expect(p.locator('#botContact')).to_contain_text('Aguardando consulta')
    assert bot('members')['you']=='especialista'
    expect(p.locator('#botContact')).to_contain_text('Identidade consultada')
    assert p.locator('.copyLine input').last.input_value()==key
    click("Concluir")
    expect(p.locator('.botRow')).to_contain_text('Canal e quadro')
    assert p.evaluate("document.querySelector('#page').scrollWidth <= document.querySelector('#page').clientWidth")
    p.locator('.botRow button').first.click()
    expect(p.locator("#send textarea")).to_have_value('@especialista ')
    box=p.locator('#send textarea')
    box.fill('/agentes')
    box.press('Enter')
    expect(result.locator('.shortcutRow')).to_have_count(1)
    result.locator('.shortcutRow').click()
    expect(box).to_have_value('@especialista ')
    box.fill('@')
    expect(p.locator('#suggestions [role=option]')).to_have_count(1)
    box.fill('Oi @gest')
    expect(p.locator('#suggestions')).to_contain_text('Gestão de Projetos')
    expect(p.locator('#suggestions [role=option]')).to_have_count(1)
    box.press('Tab')
    expect(box).to_have_value('Oi @especialista ')
    box.fill('@especialista qual foi a decisão sobre os convites?')
    box.press('Enter')
    expect(p.locator('.receipt.pending')).to_have_count(1)
    original,=bot('inbox')['messages']
    answer=bot('send',text='Cada convite vale uma vez e expira em 30 minutos.',replyTo=original['id'],requestId='reply-1')
    expect(p.locator('.receipt.replied')).to_have_count(1)
    reply=p.locator('#message-'+str(answer['message']))
    expect(reply.locator('.byline')).to_contain_text('Gestão de Projetos')
    expect(reply.locator('.byline')).to_contain_text('@especialista')
    menu('[data-view=agents]')
    click('Gerenciar')
    expect(display).to_have_value("Gestão de Projetos")
    display.fill("Ultra PM")
    click('Salvar nome')
    expect(p.locator('.botRow')).to_contain_text('Ultra PM')
    assert bot('members')['you']=='especialista'
    menu('[data-view=chat]')
    expect(reply.locator('.byline')).to_contain_text('Ultra PM')
    reply.get_by_role('button',name='Responder',exact=True).click()
    expect(box).to_have_value('@especialista ')
    box.press('Escape')
    expect(box).to_have_value('')
    expect(p.locator('#replying')).not_to_be_visible()
    reply.locator('.replyRef').click()
    expect(p.locator('dialog article')).to_have_count(2)
    p.locator('dialog article').last.get_by_role('button',name='Responder').click()
    box.fill('@especialista e se o convite já tiver expirado?')
    box.press('Enter')
    expect(p.locator('.receipt.pending')).to_have_count(1)
    second,=bot('inbox')['messages']
    assert second['replyTo']==answer['message']
    assert len(bot('context',message=second['id'])['messages'])==3
    assert p.evaluate("document.querySelector('#messages').scrollWidth <= document.querySelector('#messages').clientWidth")
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/chat-'+str(width)+'.png')
    bot('ack',message=second['id'],requestId='ack-1')
    expect(p.locator('.receipt.ack')).to_have_count(1)
    menu('[data-view=agents]')
    click('Gerenciar')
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
    mock.outcome='completed'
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
    assert all(name in {"list_agents","start_task","wait_for_task"} for name,_ in mock.calls)
    starts=[args for name,args in mock.calls if name=="start_task"]
    assert len(starts)==6 and all("Rever caso 403" in args["text"] for args in starts[1::2])
