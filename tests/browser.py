"""Run with Python Playwright and Chromium after cargo build --release."""
import os
import base64
import hashlib
import re
import json
import urllib.request
from urllib.parse import parse_qs
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
import http.server
import threading
from api import Provider
from playwright.sync_api import sync_playwright, expect


OVERFLOW="""() => [document.documentElement,...document.querySelectorAll('main,.column,.card,#messages,#settings,dialog,dialog .body,aside,.door,.gate,.pop,#commandResult')]
 .filter(e=>getComputedStyle(e).display!=='none'&&e.clientWidth>20&&e.scrollWidth>e.clientWidth+1)
 .map(e=>(e.id||e.className||e.tagName)+' '+e.scrollWidth+'>'+e.clientWidth)"""


def cards(page,section):
    heading=page.get_by_role('heading',name=re.compile('^'+section),include_hidden=True)
    return page.locator('#settings .dashSec').filter(has=heading).locator('article.uCard')


def provider(page,name):
    page.locator('dialog .provBtn').filter(has=page.get_by_text(name,exact=True)).click()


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
        response=ctx.request.get(url+"/gabarito.woff2")
        assert response.ok and response.headers["content-type"]=="font/woff2"
        assert response.body()==Path("web/gabarito.woff2").read_bytes()
        assert p.evaluate("document.fonts.ready.then(()=>document.fonts.check('16px Gabarito'))")
        assert ctx.request.get(url+"/api/session").headers["cache-control"]=="no-store"
    p.fill('#username','Gabriel')
    p.fill('#password','test-account-only')
    p.click('#enter')
    p.click('#guide #skip')
    expect(p.locator('#board .card')).to_have_count(8)
    assert not p.evaluate(OVERFLOW)
    def menu(selector):
        if width <= 860 and selector in ('[data-view=board]','[data-view=chat]'):
            return p.click('.dock '+selector)
        if width <= 860:
            p.click('#menu')
        p.click('aside '+selector)
    def tab(status):
        if width <= 860:
            p.click('[role=tab][data-tab='+status+']')
    def search(text):
        if width <= 860 and p.locator('#openSearch').is_visible():
            p.click('#openSearch')
        p.fill('#search',text)

    menu('#invite')
    if width==820:
        p.get_by_role('button',name='Gerar link').click()
        invite=p.locator('#detail').get_by_label('Código').input_value()
        p.click('#close')
    else:
        p.locator("dialog").get_by_label("E-mail",exact=True).fill("lia@example.org")
        p.get_by_role('button',name='Enviar convite').click()
        expect(p.locator('#detail-title')).to_have_text("Convite enviado")
        assert "test-provider" not in p.locator('#detail').inner_text()
        p.click('#close')
        invite=re.search(r"#invite=([0-9a-f]{64})",mock.mail["text"])[1]
    member=browser.new_context()
    q=member.new_page()
    q.set_default_timeout(5000)
    if width==820:
        q.goto(url)
        q.click('#join')
        q.fill('#code',invite)
    else:
        q.goto(url+"/#invite="+invite)
        expect(q.locator('#welcome')).to_have_text("Maracujá Core")
        assert invite not in q.url
        expect(q.locator('#code')).not_to_be_visible()
    q.fill('#username','Lia')
    q.fill('#password','test-member-only')
    q.click('#enter')
    q.click('#guide #skip')
    expect(q.locator('#role')).to_have_text('Membro')
    assert not q.locator('#invite').is_visible()
    expect(p.locator('#team .teamLine')).to_have_count(2)
    expect(p.locator('#team')).to_contain_text('Lia')
    expect(p.locator('#team')).not_to_contain_text('Atlas')
    q.locator('.queued .card').first.click()
    expect(q.locator('dialog')).to_be_visible()
    expect(q.locator('dialog .row')).to_have_count(0)
    q.click('#close')
    menu('[data-view=chat]')
    box=p.locator('#send textarea')
    result=p.locator('#commandResult')
    expect(q.locator('#addChannel')).to_be_hidden()
    q.click('aside [data-channel]')
    expect(q.locator('#chat')).to_be_visible()
    expect(q.locator('.editChannel:visible')).to_have_count(0)
    q.click('aside [data-view=board]')
    box.fill('rascunho de engenharia')
    menu('#addChannel')
    p.get_by_label('Nome do canal').fill('Produto')
    p.locator('#decide .main').click()
    expect(p.locator('#channelName')).to_have_text('#produto')
    expect(p).to_have_title('#produto, Maracujá Core')
    expect(box).to_have_value('')
    expect(p.locator('#messages article')).to_have_count(0)
    box.fill('Vamos testar')
    box.press('Enter')
    expect(p.locator('#messages article')).to_have_count(1)
    p.locator('.editChannel:visible').click()
    p.get_by_label('Nome do canal').fill('Ideias')
    p.locator('#decide .main').click()
    expect(p.locator('#channelName')).to_have_text('#ideias')
    expect(p).to_have_title('#ideias, Maracujá Core')
    expect(p.locator('#messages')).to_contain_text('Vamos testar')
    expect(q.locator('#channels')).to_contain_text('ideias')
    p.locator('.editChannel:visible').click()
    p.get_by_role('button',name='Remover canal').click()
    p.get_by_role('button',name='Confirmar remoção').click()
    expect(p.locator('#channelName')).to_have_text('#engenharia')
    expect(p).to_have_title('#engenharia, Maracujá Core')
    expect(box).to_have_value('rascunho de engenharia')
    expect(p.locator('#messages')).not_to_contain_text('Vamos testar')
    before=p.locator('#messages article').count()
    box.fill('/')
    expect(p.locator('#suggestions [role=option]')).to_have_count(4)
    box.press('ArrowDown')
    box.press('Enter')
    expect(result.locator('.bar')).to_contain_text('/resumo')
    expect(result.locator('.mini div').filter(has_text='Concluído').locator('strong')).to_have_text('2')
    expect(result.locator('.mini div').filter(has_text='A fazer').locator('strong')).to_have_text('3')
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
    expect(result.locator('.bar')).to_contain_text('/ajuda')
    result.locator('.shortcutRow').filter(has_text='/agentes').click()
    expect(result).to_contain_text('Nenhum bot')
    expect(box).to_have_value('Meu rascunho')
    p.get_by_role('button',name='Fechar resultado').click()
    expect(p.locator('#messages article')).to_have_count(before)
    p.fill('#send textarea','Revisar API <img src=x>')
    p.press('#send textarea','Enter')
    tool(p,p.locator('#messages article').filter(has_text='Revisar API'),'Criar tarefa')
    expect(q.locator('#board .card')).to_have_count(9)
    assert p.locator('img').count()==0
    def click(name):
        p.get_by_role('button',name=name,exact=True).click()
    def decide(name):
        expect(p.get_by_role('button',name=name,exact=True)).to_be_visible()
        p.wait_for_timeout(700)
        click(name)
    click('Pedir plano ao OpenBot')
    click('Pedir ajuste')
    p.fill('#decide textarea','Rever caso 403')
    click('Enviar ajuste')
    expect(p.locator('dialog')).to_contain_text('Ajuste pedido por Gabriel')
    expect(p.locator('dialog')).to_contain_text('isolado, sem acesso a arquivos sensíveis.')
    p.click('#close')
    expect(p.locator('dialog')).not_to_be_visible()
    menu('[data-view=board]')
    search('Revisar API')
    tab('queued')
    expect(p.locator('#board .card')).to_have_count(1)
    p.click('.card')
    click('Pedir plano ao OpenBot')
    expect(p.locator('dialog')).to_contain_text('Proposta de OpenBot')
    expect(p.locator('dialog')).to_contain_text('Rever caso 403')
    decide('Aprovar e concluir')
    expect(p.locator('#decide')).to_contain_text('Plano aceito · sem execução')
    expect(q.locator('.done .card')).to_have_count(3)
    p.reload()
    expect(p.locator('.done .card')).to_have_count(3)
    tab('queued')
    p.fill('#new textarea','Tarefa manual')
    click('Criar')
    expect(p.locator('#new textarea')).to_have_value('')
    expect(p.locator('dialog')).not_to_be_visible()
    p.locator('.queued .card').filter(has_text='Tarefa manual').click()
    click('Pegar')
    expect(p.locator('#decide')).to_contain_text('Com Gabriel')
    expect(p.locator('.working .card')).to_have_count(3)
    p.click('#close')
    tab('working')
    p.locator('.working .card').filter(has_text='Tarefa manual').click()
    click('Concluir')
    expect(p.locator('.done .card')).to_have_count(4)
    expect(p.locator('#decide p')).to_have_text('Concluída hoje')
    expect(p.locator('#decide button')).to_have_text(['Editar'])
    p.click('#close')
    menu('[data-view=agents]')
    expect(p.locator('#settings')).to_contain_text('OpenBot')
    expect(p.locator('#settings')).not_to_contain_text('Atlas')
    for name,label in [("OpenBot","Editor"),("GrokBot","Grok, ocupado")]:
        p.get_by_role("button",name="Testar conexão com "+name,exact=True).click()
        expect(p.locator("#settings")).to_contain_text("Agente autorizado, "+label)
    assert not p.evaluate(OVERFLOW)
    click("+ Conectar bot")
    provider(p,"OpenBot")
    display=p.get_by_label("Nome de exibição")
    handle=p.get_by_label("Identificador, usado nas menções")
    display.fill("Orion PM")
    expect(handle).to_have_value("orion-pm")
    display.fill("Gestão de Produto")
    expect(handle).to_have_value("gestao-de-produto")
    handle.fill("especialista")
    display.fill("Gestão de Projetos")
    expect(handle).to_have_value("especialista")
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/add-'+str(width)+'.png')
    p.get_by_role('checkbox').check()
    click("Criar e copiar configuração")
    expect(p.locator('#detail-title')).to_have_text('Conectar @especialista')
    key=p.locator('.copy input').last.input_value()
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
    assert p.locator('.copy input').last.input_value()==key
    click("Concluir")
    expect(cards(p,'Bots conectados')).to_contain_text('Canal e tarefas')
    assert not p.evaluate(OVERFLOW)
    cards(p,'Bots conectados').get_by_role('button',name='Mencionar').click()
    expect(p.locator("#send textarea")).to_have_value('@especialista ')
    box=p.locator('#send textarea')
    box.fill('/agentes')
    box.press('Enter')
    expect(result.locator('.shortcutRow')).to_have_count(1)
    result.locator('.shortcutRow').click()
    expect(box).to_have_value('@especialista ')
    box.fill('@')
    expect(p.locator('#suggestions [role=option]')).to_have_count(2)
    expect(p.locator('#suggestions')).to_contain_text('@Lia')
    box.fill('Oi @gest')
    expect(p.locator('#suggestions')).to_contain_text('Gestão de Projetos')
    expect(p.locator('#suggestions [role=option]')).to_have_count(1)
    box.press('Tab')
    expect(box).to_have_value('Oi @especialista ')
    box.fill('@especialista qual foi a decisão sobre os convites?')
    box.press('Enter')
    expect(p.locator('.receipt.pending')).to_have_count(1)
    expect(p.locator('.receipt.pending')).to_have_text('@especialista: sem aviso automático')
    p.locator('.receipt.pending').click()
    expect(p.locator('#detail')).to_contain_text('não envia avisos automáticos')
    p.click('#close')
    original,=bot('inbox')['messages']
    expect(p.locator('.receipt.pending')).to_have_text('@especialista consultou')
    answer=bot('send',text='Cada convite vale uma vez e expira em 30 minutos.',replyTo=original['id'],requestId='reply-1')
    expect(p.locator('.receipt.replied')).to_have_count(1)
    reply=p.locator('#message-'+str(answer['message']))
    expect(reply.locator('.byline')).to_contain_text('Gestão de Projetos')
    expect(reply.locator('.byline')).to_contain_text('@especialista')
    menu('[data-view=agents]')
    click('Gerenciar')
    expect(display).to_have_value("Gestão de Projetos")
    display.fill("Orion PM")
    click('Salvar nome')
    expect(cards(p,'Bots conectados')).to_contain_text('Orion PM')
    assert bot('members')['you']=='especialista'
    menu('[data-view=chat]')
    expect(reply.locator('.byline')).to_contain_text('Orion PM')
    tool(p,reply,'Responder')
    expect(box).to_have_value('@especialista ')
    box.press('Escape')
    expect(box).to_have_value('')
    expect(p.locator('#replying')).not_to_be_visible()
    reply.locator('.quote').click()
    expect(p.locator('dialog article')).to_have_count(2)
    p.locator('#decide').get_by_role('button',name='Responder').click()
    box.fill('@especialista e se o convite já tiver expirado?')
    box.press('Enter')
    expect(p.locator('.receipt.pending')).to_have_count(1)
    second,=bot('inbox')['messages']
    assert second['replyTo']==answer['message']
    assert len(bot('context',message=second['id'])['messages'])==3
    assert not p.evaluate(OVERFLOW)
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/chat-'+str(width)+'.png')
    bot('ack',message=second['id'],requestId='ack-1')
    expect(p.locator('.receipt.ack')).to_have_count(1)
    menu('[data-view=agents]')
    def automatic():
        click('Gerenciar')
        click('Configurar OpenBot')
    automatic()
    click('Iniciar pareamento')
    expect(p.locator('#hookPair')).to_contain_text('Aguardando @especialista até')
    p.get_by_text('Ler a instrução',exact=True).click()
    instructions=p.locator('#hookPair details p').inner_text()
    assert '/hooks/openbot/pair' in instructions and key not in instructions
    ticket=bot('members')['webhookTicket']
    assert ticket not in instructions
    assert not p.evaluate(OVERFLOW)
    click('Cancelar pareamento')
    expect(p.locator('#hookPair')).to_contain_text('Parear pelo chat')
    click('Iniciar pareamento')
    expect(p.locator('#hookPair')).to_contain_text('Aguardando @especialista até')
    ticket=bot('members')['webhookTicket']
    payload=json.dumps(dict(url=mock.hook,key="whsec_"+"A"*43+"=")).encode()
    req=urllib.request.Request(url+"/hooks/openbot/pair",payload,
        {"Authorization":"Bearer "+ticket,"Content-Type":"application/json"})
    with urllib.request.urlopen(req,timeout=4) as response:
        assert json.load(response)["waitingForMcp"]
    expect(p.locator('#hookPair')).to_contain_text("aguardando confirmação pelo MCP")
    name,packet=mock.calls[-1]
    assert name=="webhook"
    assert bot('members',confirmWebhook=packet["body"]["data"]["challenge"])["webhookConfirmed"]
    expect(p.locator('#hookPair')).to_contain_text("Webhook confirmado por @especialista")
    click('Desativar respostas')
    expect(p.locator('dialog')).not_to_be_visible()
    automatic()
    p.get_by_text('Usar conexão MCP de saída',exact=True).click()
    p.get_by_label('URL pública do OpenBot').fill(mock.url)
    p.get_by_label('Chave do OpenBot').fill('test-provider')
    click('Verificar conexão')
    p.get_by_label('Agente do OpenBot').select_option('agent-editor')
    click('Ativar respostas')
    expect(p.locator('dialog')).not_to_be_visible()
    expect(cards(p,'Bots conectados')).to_contain_text('Teste uma menção')
    expect(cards(p,'Bots conectados')).not_to_contain_text('Responde sozinho')
    automatic()
    expect(p.locator('#detail')).to_contain_text('Ativas com o agente Editor')
    expect(p.get_by_label('Chave do OpenBot')).to_have_value('')
    click('Verificar conexão salva')
    expect(p.locator('#detail')).to_contain_text('OpenBot acessível, Editor')
    p.click('#close')
    menu('[data-view=chat]')
    box.fill('@especialista mensagem para o agente')
    box.press('Enter')
    expect(p.locator('.receipt.pending')).to_have_text('@especialista: aviso aceito')
    p.locator('.receipt.pending').click()
    expect(p.locator('#detail')).to_contain_text('Confira no chat principal')
    expect(p.get_by_role('button',name='Reenviar aviso')).to_be_visible()
    p.click('#close')
    third,=bot('inbox')['messages']
    bot('send',text='ok',replyTo=third['id'],requestId='reply-3')
    expect(p.locator('.receipt.replied')).to_have_count(2)
    menu('[data-view=agents]')
    expect(cards(p,'Bots conectados')).to_contain_text('Responde sozinho')
    automatic()
    click('Desativar respostas')
    expect(p.locator('dialog')).not_to_be_visible()
    expect(cards(p,'Bots conectados')).not_to_contain_text('Responde sozinho')
    p.locator('.dashHead').get_by_role('button',name='+ Nova equipe').click()
    p.get_by_label('Nome da equipe').fill('Produto')
    p.get_by_role('checkbox').check()
    click('Salvar equipe')
    click('Mencionar equipe Produto')
    expect(p.locator('#send textarea')).to_have_value('@Produto ')
    menu('[data-view=agents]')
    click('Gerenciar')
    click('Permissões')
    p.get_by_label('Delegar tarefas').uncheck()
    with p.expect_response(lambda r:'/api/state' in r.url and r.ok) as updated:
        click('Salvar permissões')
    updated.value.body()
    expect(p.locator('dialog')).not_to_be_visible()
    click('Gerenciar')
    click('Permissões')
    expect(p.get_by_label('Delegar tarefas')).not_to_be_checked()
    p.click('#close')
    click('Gerenciar')
    click('Remover bot')
    click('Confirmar')
    expect(cards(p,'Bots conectados')).to_have_count(0)
    # The second project starts empty. A previous member has no access until granted.
    menu('[data-view=board]')
    p.click('#projectBtn')
    p.click('#projectMenu .projAdd')
    expect(p.locator('#currentProject')).to_have_text('Maracujá Core')
    p.get_by_label('Nome do projeto').fill('Produto')
    click('Criar projeto')
    expect(p.locator('#currentProject')).to_have_text('Produto')
    expect(p.locator('#board .card')).to_have_count(0)
    expect(q.locator('#projectMenu [role=option]')).to_have_count(1)
    menu('[data-view=access]')
    click('+ Incluir quem já tem conta')
    click('Incluir Lia')
    p.get_by_role('checkbox').check()
    click('Salvar acesso')
    expect(cards(p,'Pessoas')).to_have_count(2)
    expect(q.locator('#projectMenu [role=option]')).to_have_count(2)
    q.click('#projectBtn')
    q.get_by_role('option',name='Produto').click()
    expect(q.locator('#currentProject')).to_have_text('Produto')
    q.click('aside [data-view=agents]')
    q.get_by_role('button',name='+ Solicitar bot').click()
    provider(q,'OpenBot')
    q.get_by_label('Nome de exibição').fill('Hexa Developer')
    q.get_by_role('checkbox').check()
    q.get_by_role('button',name='Enviar solicitação').click()
    expect(cards(q,'Bots conectados')).to_contain_text('Aguardando aprovação')
    menu('[data-view=agents]')
    expect(cards(p,'Pedidos de acesso')).to_contain_text('Lia')
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/access-'+str(width)+'.png')
    assert not p.evaluate(OVERFLOW)
    click('Analisar pedido')
    click('Aprovar acesso')
    q.get_by_role('button',name='Gerar chave').click()
    expect(q.locator('.copy input').last).to_have_value(re.compile('^Bearer mar_.*'))
    q.get_by_role('button',name='Concluir').click()
    expect(cards(q,'Bots conectados')).to_contain_text('OpenBot')
    expect(cards(q,'Bots conectados')).to_contain_text('Por Lia')
    expect(cards(q,'Bots conectados')).to_contain_text('Só canal')
    menu('[data-view=access]')
    click('Editar acesso')
    p.on('dialog',lambda d:d.accept())
    click('Remover acesso')
    expect(q.locator('#currentProject')).to_have_text('Maracujá Core')
    expect(q.locator('#projectMenu [role=option]')).to_have_count(1)
    menu('[data-view=github]')
    expect(p).to_have_title('Integrações, Produto')
    expect(p.locator('aside [data-view=github]')).to_have_attribute('aria-current','page')
    expect(cards(p,'Serviços')).to_have_count(2)
    click('Preparar GitHub')
    expect(p.locator('#detail-title')).to_have_text('Cadastrar app compartilhado')
    p.click('#close')
    menu('[data-view=agents]')
    click('+ Conectar bot')
    provider(p,'Grok Bot')
    expect(p.locator('#detail-title')).to_have_text('Conectar Grok Bot')
    p.click('#close')
    menu('[data-view=github]')
    expect(p.get_by_role('button',name='Configurar app compartilhado')).to_have_count(0)
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/hub-'+str(width)+'.png')
    click('Opções do servidor')
    click('Configurar app compartilhado')
    expect(p.locator('#detail-title')).to_have_text('Cadastrar app compartilhado')
    submit=p.get_by_role('button',name='Revisar no GitHub')
    p.get_by_label('Proprietário do app no GitHub').fill('seatrunk')
    expect(submit).to_be_disabled()
    p.get_by_label('Entendo que o app será público').check()
    expect(submit).to_be_enabled()
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/shared-'+str(width)+'.png')
    p.click('#close')
    click('Opções do servidor')
    click('Conectar repositório')
    p.get_by_label('Organização/repositório').fill("seatrunk/piloto")
    expect(p.locator('#detail-title')).to_have_text('Conectar pelo GitHub MCP')
    expect(p.get_by_role('button',name='Continuar no GitHub')).to_be_visible()
    expect(p.get_by_label('Token do GitHub')).to_be_hidden()
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/mcp-'+str(width)+'.png')
    if width==1440:
        p.route('https://github.com/**',lambda route:route.fulfill(content_type='text/html',body=f'<a href="{url}/?state=demo&amp;error=cancelled">Voltar</a>'))
        with p.expect_request('https://github.com/settings/apps/new**') as posted:
            click('Continuar no GitHub')
        assert posted.value.method=='POST'
        manifest=json.loads(parse_qs(posted.value.post_data)['manifest'][0])
        assert manifest['url']==url+'/'
        assert manifest['hook_attributes']==dict(active=False,url=url+'/hooks/github/app')
        assert manifest['public'] is False and manifest['default_permissions']['contents']=='read'
        p.get_by_role('link',name='Voltar').click()
        expect(p.locator('#toast')).to_have_text('Autorização cancelada.')
        expect(p.locator('#currentProject')).to_have_text('Produto')
        click('Opções do servidor')
        click('Conectar repositório')
        p.get_by_label('Organização/repositório').fill("seatrunk/piloto")
    p.get_by_text('Usar token manualmente',exact=True).click()
    p.get_by_label('Organização/repositório').fill('seatrunk/ausente')
    p.get_by_label('Token do GitHub').fill('test-provider')
    click('Testar e conectar')
    expect(p.locator('#problem')).to_contain_text('não encontrado ou sem acesso')
    expect(cards(p,'Repositórios')).to_have_count(0)
    p.get_by_label('Organização/repositório').fill('seatrunk/piloto')
    click('Testar e conectar')
    expect(cards(p,'Repositórios')).to_have_count(1)
    repo=cards(p,'Repositórios')
    repo.get_by_role('button',name='Abrir repositório').click()
    click('Issues')
    click('Vincular tarefa')
    expect(p.locator('#detail-title')).to_contain_text('Ajustar a busca')
    p.click('#close')
    repo.get_by_role('button',name='Abrir repositório').click()
    expect(p.get_by_role('button',name='Pull requests')).to_have_attribute('aria-pressed','true')
    click('Fazer merge')
    click('Enviar para aprovação')
    expect(p.locator('dialog [role=status]')).to_have_text('Pedido 1 enviado para aprovação.')
    p.click('#close')
    expect(cards(p,'Aprovações pendentes')).to_have_count(1)
    if os.environ.get('CHAT_SCREENSHOTS'):
        p.screenshot(path='/tmp/github-'+str(width)+'.png')
    assert not p.evaluate(OVERFLOW)
    click('Revisar')
    expect(p.locator('pre')).to_contain_text("a"*40)
    expect(p.locator('#detail .note').first).to_have_text(re.compile(r'^Gabriel pediu (hoje|ontem) às \d\d:\d\d\. PR #12\.$'))
    click('Recusar')
    expect(p.locator('#toast')).to_have_text('Pedido 1 recusado.')
    expect(cards(p,'Aprovações pendentes')).to_have_count(0)
    repo.get_by_role('button',name='Abrir repositório').click()
    click('Configurar webhook')
    expect(p.locator('.copy input').first).to_have_value(re.compile(r'.+/hooks/github/1'))
    p.click('#close')
    repo.get_by_role('button',name='Abrir repositório').click()
    expect(p.locator('dialog')).to_contain_text('Webhook ativo.')
    click('Desconectar repositório')
    expect(cards(p,'Repositórios')).to_have_count(0)
    menu('#exit')
    expect(p.locator('#username')).to_be_visible()
    assert not errors, errors
    member.close()
    ctx.close()
    print('OK',width)


class Person:
    def __init__(self,url,name,invite=None):
        self.url,self.name,self.cookie=url,name,""
        self.post("session",name=name,password="test-account-only",invite=invite)

    def post(self,route,**data):
        return self.send(route,json.dumps(data).encode())

    def send(self,route,data=None):
        req=urllib.request.Request(self.url+"/api/"+route,data,{"Content-Type":"application/json","Cookie":self.cookie})
        with urllib.request.urlopen(req,timeout=5) as resp:
            if resp.headers.get("Set-Cookie"):
                self.cookie=resp.headers["Set-Cookie"].split(";")[0]
            raw=resp.read()
            return json.loads(raw) if raw else None

    def act(self,action,**data):
        return self.post("commands",action=action,**data)["id"]

    def task(self,key):
        return next(t for t in self.send("state")["tasks"] if t["id"]==key)

    def open(self,browser,width,errors):
        ctx=browser.new_context(viewport={"width":width,"height":850})
        name,value=self.cookie.split("=",1)
        ctx.add_cookies([dict(name=name,value=value,url=self.url)])
        p=ctx.new_page()
        p.set_default_timeout(5000)
        p.on("pageerror",lambda e:errors.append(str(e)))
        return p


def call(url,token,name,**arguments):
    body=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="maracuja_"+name,arguments=arguments))
    req=urllib.request.Request(url+"/mcp",json.dumps(body).encode(),{"Authorization":"Bearer "+token,"Content-Type":"application/json"})
    with urllib.request.urlopen(req,timeout=5) as resp:
        result=json.load(resp)["result"]
    assert not result.get("isError"),result
    return result["structuredContent"]


class Crew:
    def __init__(self,url):
        self.url=url
        self.admin=Person(url,"Ana")
        self.member=Person(url,"Bia",self.admin.post("invite")["code"])
        self.viewer=Person(url,"Caio",self.admin.post("invite",role="viewer")["code"])
        self.token=self.admin.post("bots",action="add",handle="editor",displayName="Redação",board=True,platform="MCP")["token"]

    def deliver(self,title,text,tag="Produto"):
        key=self.admin.act("create",text=title,tag=tag)
        self.admin.act("delegate",id=key,version=0,agent="@editor")
        self.submit(key,1,text)
        return key

    def submit(self,key,version,text):
        call(self.url,self.token,"submit",id=key,version=version,text=text,requestId=f"{key}-{version}")

    def again(self,key,version,text):
        self.admin.act("delegate",id=key,version=version,agent="@editor")
        self.submit(key,version+1,text)


def after_update(p,action):
    with p.expect_response(lambda r:"/api/state" in r.url and r.ok) as event:
        action()
    event.value.body()
    p.evaluate("()=>new Promise(requestAnimationFrame)")


def hold_adjustment(p,crew,key,version):
    held=[]
    p.route('**/api/commands',lambda route:held.append(route))
    p.get_by_role('button',name='Enviar ajuste').click()
    for _ in range(100):
        if held:
            break
        p.wait_for_timeout(20)
    after_update(p,lambda:crew.member.act("revise",id=key,version=version,text="Chegou antes"))
    p.wait_for_timeout(100)
    with p.expect_response('**/api/commands') as answer:
        held[0].continue_()
    assert answer.value.status==409
    p.unroute('**/api/commands')


def tool(p,row,name):
    if p.viewport_size["width"]<=860:
        if not row.locator('.tools').get_by_role('button',name=name).is_visible() or 'on' not in row.get_attribute('class').split():
            row.locator('p').click()
    else:
        row.hover()
    row.locator('.tools').get_by_role('button',name=name,exact=True).click()


def strips(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member,viewer=crew.admin,crew.member,crew.viewer
    deliver,submit=crew.deliver,crew.submit
    phone=width<=860

    p=admin.open(browser,width,errors)
    p.goto(url)

    panel,bar,problem=p.locator('dialog'),p.locator('#decide'),p.locator('#problem')

    def article(key):
        return p.locator('.review .card').filter(has_text=key)

    def show(key):
        article(key).click()
        expect(p.locator('#ref')).to_have_text(key)
        return bar.get_by_role('button',name='Pedir ajuste')

    def tab(status):
        if phone:
            p.click(f'[role=tab][data-tab={status}]')

    def search(text):
        if phone and p.locator('#openSearch').is_visible():
            p.click('#openSearch')
        p.fill('#search',text)

    def live(action):
        after_update(p,action)

    review=p.locator('.column.review')
    yellow='rgb(255, 209, 46)'
    expect(review).to_have_css('background-color',yellow)
    expect(p.locator('.queued .vazia')).to_have_text('Escreva aqui em cima ou transforme uma mensagem em tarefa.')
    expect(p.locator('.working .vazia')).to_have_text('Ninguém pegou nada ainda.')
    expect(p.locator('.done .vazia')).to_have_text('Nada concluído ainda.')
    expect(p.locator('.vazia .fruit')).to_have_count(4)
    if phone:
        expect(p.locator('[role=tab][data-tab=queued]')).to_have_attribute('aria-selected','true')
        expect(p.locator('[role=tab][data-tab=review]')).to_have_text('Revisão 0')
        tab('review')
        expect(p.locator('.top')).to_have_css('background-color',yellow)
    expect(review.locator('.vazia')).to_have_text('Nada para revisar.')
    expect(review.locator('.vazia')).to_be_visible()
    lower=deliver('Exportação em CSV','Incluí a marca no começo do arquivo.','Engenharia')
    upper=deliver('Convite por e-mail','O convite vale sete dias.')
    expect(review.locator('.card')).to_have_count(2)
    expect(review.locator('.vazia')).to_have_count(0)
    expect(article(upper)).to_contain_text('1ª proposta')
    show(upper)
    approve=bar.get_by_role('button',name='Aprovar e concluir')
    expect(approve).to_be_visible()
    p.wait_for_timeout(700)
    box=approve.bounding_box()
    spot=(box["x"]+box["width"]/2,box["y"]+box["height"]/2)
    p.mouse.click(*spot)
    p.mouse.click(*spot)
    expect(bar.get_by_role('button',name='Próxima em revisão').or_(p.locator('#ref').get_by_text(lower))).to_be_visible()
    if p.locator('#ref').inner_text()==upper:
        expect(bar).to_contain_text('Aprovada e concluída agora')
        expect(bar.locator('.scene')).to_have_count(1)
        bar.get_by_role('button',name='Próxima em revisão').click()
    p.mouse.click(*spot)
    approve.press('Enter')
    p.wait_for_timeout(300)
    assert admin.task(upper)["status"]=="done"
    assert admin.task(lower)["status"]=="review"
    p.click('#close')

    show(lower).click()
    field=p.get_by_label('Ajuste para '+lower)
    expect(field).to_be_focused()
    p.get_by_role('button',name='Enviar ajuste').click()
    expect(field).to_be_focused()
    assert admin.task(lower)["status"]=="review"
    field.press('Escape')
    expect(field).to_have_count(0)
    expect(panel).to_be_visible()
    bar.get_by_role('button',name='Pedir ajuste').click()
    field.fill('Conferir no Excel')
    field.evaluate("node=>node.setSelectionRange(2,5)")
    live(lambda:member.act("message",text="Mensagem de outra pessoa"))
    expect(field).to_have_value('Conferir no Excel')
    expect(field).to_be_focused()
    assert field.evaluate("node=>[node.selectionStart,node.selectionEnd]")==[2,5]
    live(lambda:member.act("revise",id=lower,version=2,text="Outro pedido"))
    expect(field).to_have_value('Conferir no Excel')
    p.get_by_role('button',name='Enviar ajuste').click()
    expect(problem).to_contain_text('A tarefa mudou. Confira')
    expect(field).to_have_value('Conferir no Excel')
    p.get_by_role('button',name='Cancelar').click()
    expect(panel).to_contain_text('Ajuste pedido por Bia')
    p.click('#close')
    expect(review.locator('.card')).to_have_count(0)
    admin.act("delegate",id=lower,version=3,agent="@editor")
    submit(lower,4,'Conferido no Excel.')
    expect(article(lower)).to_contain_text('2ª proposta')
    adjust=show(lower)
    expect(panel.locator('.asked')).to_have_text('Bia pediu ajuste: “Outro pedido”')
    adjust.click()
    field.fill('Falta o teste')
    p.get_by_role('button',name='Enviar ajuste').click()
    expect(review.locator('.card')).to_have_count(0)
    assert admin.task(lower)["history"][-1]["note"]=="Falta o teste"
    p.click('#close')
    admin.act("delegate",id=lower,version=6,agent="@editor")
    submit(lower,7,'Com o teste.')
    raced=deliver('Envio cruzado','Primeira versão.')
    show(raced).click()
    field=p.get_by_label('Ajuste para '+raced)
    field.fill('Texto que não pode sumir')
    hold_adjustment(p,crew,raced,2)
    expect(problem).to_contain_text('A tarefa mudou')
    expect(field).to_be_visible()
    expect(field).to_have_value('Texto que não pode sumir')
    p.get_by_role('button',name='Cancelar').click()
    p.click('#close')
    expect(review.locator('.card')).to_have_count(1)
    member.act("take",id=raced,version=3)
    member.act("complete",id=raced,version=4)
    expect(p.locator('.queued .card')).to_have_count(0)

    tab('queued')
    draft=p.locator('#new textarea')
    draft.fill('Rascunho da tarefa')
    p.get_by_text('Pesquisa',exact=True).click()
    draft.focus()
    draft.evaluate("node=>node.setSelectionRange(3,3)")
    live(lambda:member.act("message",text="Outra mensagem"))
    expect(draft).to_have_value('Rascunho da tarefa')
    expect(draft).to_be_focused()
    assert draft.evaluate("node=>node.selectionStart")==3
    expect(p.get_by_role('radio',name='Pesquisa')).to_be_checked()
    p.get_by_role('button',name='Criar',exact=True).click()
    created=p.locator('.queued .card')
    expect(created).to_have_count(1)
    expect(created).to_contain_text('Pesquisa')
    expect(created).to_be_focused()
    expect(draft).to_have_value('')
    expect(p.locator('dialog')).not_to_be_visible()

    mock.plan='Passo do plano.\n'*100
    plan=admin.act("create",text="Planejar a migração",tag="Engenharia")
    admin.act("start",id=plan,version=0,agent="GrokBot")
    tab('review')
    expect(article(plan)).to_contain_text('Grok')
    del mock.plan
    expect(article(plan).get_by_role('button')).to_have_count(0)
    show(plan)
    expect(bar.get_by_role('button',name='Ver restante')).to_be_visible()
    expect(bar.get_by_role('button',name='Aprovar e concluir')).to_have_count(0)
    p.click('#close')

    def found(text,*keys):
        search(text)
        expect(p.locator('#board .card')).to_have_count(len(keys))
        for key in keys:
            expect(p.locator('#board .card').filter(has_text=key)).to_have_count(1)

    found('redacao',lower,upper)
    found('@editor exportacao',lower)
    found('ENGENHARIA csv',lower)
    found('engenharia',lower,plan)
    found('grok',plan)
    found(lower.lower(),lower)
    found('exportacao',lower)
    expect(article(lower).locator('.hit')).to_have_text('Exportação')
    expect(p.locator('.review h2')).to_have_text('Em revisão 1 de 2')
    if phone:
        expect(p.locator('#hiddenReviews')).to_have_text('1 de 2 em revisão')
    found('inexistente')
    expect(p.locator('.queued .none')).to_have_text('Nada com “inexistente”.')
    live(lambda:member.act("message",text="Durante a busca"))
    expect(p.locator('#search')).to_have_value('inexistente')
    expect(p.locator('#search')).to_be_focused()
    p.press('#search','Escape')
    expect(p.locator('#search')).to_have_value('')
    expect(p.locator('.queued .card')).to_have_count(1)

    if phone:
        first=p.locator('[role=tab][data-tab=review]')
        first.focus()
        first.press('ArrowRight')
        expect(p.locator('[role=tab][data-tab=working]')).to_be_focused()
        expect(p.locator('.column:visible')).to_have_class('column working')
        p.keyboard.press('ArrowLeft')
        p.keyboard.press('ArrowLeft')
        expect(p.locator('.column:visible')).to_have_class('column done')
        p.click('.dock [data-view=chat]')
        expect(p.locator('#topChannel')).to_have_text('#engenharia')
        p.click('#waiting')
        expect(first).to_have_attribute('aria-selected','true')
        expect(p.locator('.review .card:visible')).to_have_count(2)
        p.click('.dock [data-view=board]')
        expect(first).to_have_attribute('aria-selected','true')
    else:
        p.click('aside [data-channel]')
        expect(p.locator('.review h2')).to_have_text('Em revisão no projeto 2')
        expect(article(lower)).to_contain_text('#engenharia')
        expect(p.locator('.column:visible')).to_have_count(1)
        p.fill('#search','migracao')
        expect(p.locator('#chat')).to_be_hidden()
        expect(p.locator('#search')).to_be_focused()
        expect(p.locator('.review .card')).to_have_count(1)
        p.press('#search','Escape')
        p.locator('.review .card').first.focus()
        p.keyboard.press('/')
        expect(p.locator('#search')).to_be_focused()
    for n in range(6):
        admin.act("complete",id=admin.act("create",text=f"Concluída {n}"),version=0)
    tab('done')
    expect(p.locator('.done .card')).to_have_count(5)
    expect(p.locator('.done .card').first).to_contain_text('Concluída 5')
    expect(p.locator('.done .card').first).to_contain_text('hoje')
    p.locator('.done .colMoreBtn').click()
    expect(p.locator('.done .card')).to_have_count(8)
    assert not p.evaluate(OVERFLOW)

    q=viewer.open(browser,width,errors)
    q.goto(url)
    expect(q.locator('.review .card')).to_have_count(2)
    expect(q.locator('.review').get_by_role('button')).to_have_count(2)
    expect(q.locator('#new')).to_have_count(0)
    expect(q.locator('#team button:visible')).to_have_count(0)
    expect(q.locator('#team .teamLine')).to_have_count(4)
    expect(q.locator('.act:visible').filter(has_text=re.compile('canal|Convidar'))).to_have_count(0)
    q.context.close()

    q=member.open(browser,width,errors)
    q.clock.install()
    q.goto(url)
    if phone:
        q.click('[role=tab][data-tab=queued]')
    card=q.locator('.queued .card').first
    expect(card).to_contain_text('instantes')
    card.evaluate("node=>node.sameNode=true")
    q.clock.fast_forward("05:00")
    expect(card).to_contain_text(re.compile(r"[56] min"))
    assert card.evaluate("node=>node.sameNode")
    q.route('**/api/events**',lambda route:route.abort())
    expect(q.locator('#connection')).to_be_hidden()
    q.reload()
    expect(q.locator('#connection')).to_have_text('Sem conexão. Tentando de novo.')
    expect(q.locator('#connection')).to_be_visible()
    q.unroute('**/api/events**')
    q.reload()
    expect(q.locator('#connection')).to_be_hidden()
    q.context.close()
    p.context.close()
    assert not errors,errors
    print('OK faixas',width)


STATES=('queued','working','review','done')
LANES={1920:424,1440:304,1366:288,1024:288}
COLORS=['rgb(29, 28, 23)','rgb(40, 39, 32)','rgb(255, 209, 46)','rgb(20, 19, 15)']
MOVED="""async ms=>{
  const seen=new Set(),watch=new MutationObserver(list=>{for(const item of list){const drawing=item.target.closest('svg');if(drawing)seen.add(drawing)}})
  watch.observe(document.body,{subtree:true,attributes:true,attributeFilter:['d','transform']})
  await new Promise(done=>setTimeout(done,ms))
  watch.disconnect()
  return [...seen].map(node=>node.closest('dialog')?'modal':node.closest('.card')?.dataset.open||'fora')
}"""


def lanes(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    phone=width<=860
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel=p.locator('dialog')

    def tab(status):
        if phone:
            p.click(f'[role=tab][data-tab={status}]')

    def even(place):
        if phone:
            return fits(p)
        before=p.viewport_size
        for size,lane in LANES.items():
            p.set_viewport_size(dict(width=size,height=850))
            found=p.evaluate("()=>[...document.querySelectorAll('#board>.column')].map(node=>node.getBoundingClientRect().width)")
            assert found==[lane]*4,(place,size,found)
        p.set_viewport_size(before)
        fits(p)

    expect(p.locator('#board .vazia')).to_have_count(4)
    even('vazio')
    long='Quando o fornecedor troca de conta no meio do mês os boletos continuam com a conta antiga '*9
    keys=dict(queued=admin.act("create",text=long[:700]),review=crew.deliver('Exportação em CSV','Incluí a marca.'))
    for status in ('working','done'):
        keys[status]=admin.act("create",text='Tarefa em '+status)
    member.act("take",id=keys['working'],version=0)
    member.act("complete",id=keys['done'],version=0)
    for status,key in keys.items():
        expect(p.locator(f'.column.{status} [data-open="{key}"]')).to_have_count(1)
        expect(p.locator(f'.column.{status} .card')).to_have_count(1)
    even('com cards')
    looks=p.evaluate("()=>[...document.querySelectorAll('#board>.column')].map(node=>[getComputedStyle(node).backgroundColor,getComputedStyle(node.querySelector('.card')).backgroundColor])")
    assert [look[0] for look in looks]==COLORS and {look[1] for look in looks}=={'rgb(52, 50, 42)'},looks
    tab('queued')
    clip=p.locator('.queued .card b')
    assert clip.evaluate("node=>node.clientHeight===2*parseFloat(getComputedStyle(node).lineHeight)&&node.scrollHeight>node.clientHeight")
    expect(p.locator('.queued .card .cardMore')).to_have_text('Ver detalhes')

    for status,key in keys.items():
        tab(status)
        card=p.locator(f'.column.{status} .card')
        card.scroll_into_view_if_needed()
        spots=[card.locator('b'),card.locator('.pill')] if status!='queued' else [card.locator('b')]
        actions=[spot.click for spot in spots]+[lambda:card.click(position=dict(x=3,y=3)),lambda:card.press('Enter'),lambda:card.press('Space')]
        for action in actions:
            action()
            expect(panel).to_be_visible()
            expect(p.locator('#ref')).to_have_text(key)
            p.click('#close')
            expect(card).to_be_focused()
    if not phone:
        p.keyboard.press('Shift+Tab')
        p.locator('.review .card').focus()
        expect(p.locator('.review .card')).to_have_css('outline-color','rgb(23, 21, 14)')
        p.locator('.working .card').click()
        even('com tarefa aberta')
        p.click('#close')
        p.fill('#search','exportacao')
        expect(p.locator('#board .card')).to_have_count(1)
        even('com busca')
        p.fill('#search','')
        head=p.locator('.queued h2')
        for n in range(12):
            admin.act("create",text=f"Item {n}")
        expect(p.locator('.queued .card')).to_have_count(13)
        p.locator('.column.queued').evaluate("node=>node.scrollTop=200")
        assert p.locator('.column.queued').evaluate("node=>node.scrollTop")==200 and head.bounding_box()["y"]==0
        p.set_viewport_size(dict(width=1024,height=850))
        assert p.locator('#board').evaluate("node=>{node.scrollLeft=9999;return node.scrollLeft}")==196+4*288-1024
        p.set_viewport_size(dict(width=width,height=850))
        p.click('aside [data-channel]')
        yellow=p.locator('.column.review')
        assert yellow.bounding_box()["width"]==304
        member.act("revise",id=keys['review'],version=2,text="Falta o acento")
        expect(yellow).to_be_hidden()
        expect(p.locator('#board')).to_be_hidden()
        p.click('aside [data-view=board]')
        expect(yellow).to_be_visible()
        card=p.locator('.working .card')
        card.focus()
        after_update(p,lambda:member.act("complete",id=keys['working'],version=1))
        moved=p.locator(f'.done [data-open="{keys["working"]}"]')
        expect(moved).to_be_focused()
        assert moved.evaluate("node=>node.tabIndex")==0
    p.context.close()
    assert not errors,errors
    print('OK colunas',width)


def holders(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    phone=width<=860
    limit=Person(url,"W"*32,admin.post("invite")["code"])
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel=p.locator('dialog')

    def tab(status):
        if phone:
            p.click(f'[role=tab][data-tab={status}]')

    def holds(key,status,name,peel):
        tab(status)
        card=p.locator(f'.column.{status} [data-open="{key}"]')
        expect(card).to_be_visible()
        text=name+(' escrevendo…' if admin.task(key)["status"]=="running" else '') if name else None
        for place,label in ((card,text),(panel.locator('.head'),name)):
            if place!=card:
                card.click()
            mark=place.locator('.pill')
            expect(mark).to_have_count(1 if name else 0)
            if name:
                expect(mark).to_have_text(label)
                expect(mark.locator('.fruit')).to_have_class(f'fruit v{peel}')
        p.click('#close')

    key=admin.act("create",text="Trocar de mãos")
    holds(key,'queued',None,0)
    member.act("take",id=key,version=0)
    holds(key,'working','Bia',1)
    member.act("return",id=key,version=1)
    holds(key,'queued',None,0)
    limit.act("take",id=key,version=2)
    holds(key,'working',limit.name,3)
    tab('working')
    mark=p.locator('.working .pill')
    if width!=820:
        assert mark.evaluate("node=>{const text=node.lastChild,card=node.closest('.card');return text.scrollWidth>text.clientWidth&&node.getBoundingClientRect().right<=card.getBoundingClientRect().right-13}")
    fits(p)
    limit.act("return",id=key,version=3)
    admin.act("delegate",id=key,version=4,agent="@editor")
    holds(key,'working','@editor',4)
    tab('working')
    settled(p,lambda found:key not in found,700,MOVED)
    crew.submit(key,5,'Pronto.')
    holds(key,'review','@editor',4)
    member.act("approve",id=key,version=6)
    holds(key,'done','@editor',4)

    plan=admin.act("create",text="Planejar a migração")
    mock.outcome='running'
    try:
        admin.act("start",id=plan,version=0,agent="GrokBot")
        tab('working')
        writing=p.locator(f'.working [data-open="{plan}"] .pill')
        expect(writing).to_have_text('Grok escrevendo…')
        assert plan in p.evaluate(MOVED,700)
        holds(plan,'working','Grok',0)
        p.locator(f'.working [data-open="{plan}"]').click()
        expect(panel.locator('.preparo')).to_have_text('Grok está escrevendo o plano.')
        expect(p.locator('#decide')).to_have_text('Em andamento há instantes')
        assert panel.locator('.preparo .scene').bounding_box()["width"]==180
        settled(p,lambda found:set(found)=={'modal'},900,MOVED)
    finally:
        mock.outcome='completed'
    expect(panel.locator('.preparo')).to_have_count(0,timeout=9000)
    expect(p.locator('#decide')).to_contain_text('Aguardando decisão')
    p.click('#close')
    holds(plan,'review','Grok',0)
    tab('review')
    settled(p,lambda found:plan not in found,700,MOVED)

    local=Person(url,"Local",admin.post("invite")["code"])
    own=admin.act("create",text="Com a pessoa de nome Local")
    local.act("take",id=own,version=0)
    holds(own,'working','Local',3)

    admin.post("bots",action="add",handle="revisor",displayName="Revisora de textos longos e notas",board=True,platform="MCP")
    for _ in range(2):
        admin.act("message",text="@editor @revisor confere?")
    if phone:
        p.click('#menu')
    team=p.locator('#team .teamLine')
    reviewer=p.locator('#team [data-key="bot-revisor"]')
    expect(reviewer.locator('small')).to_have_text('2')
    expect(reviewer.locator('small')).to_have_attribute('title','2 na caixa')
    expect(p.locator('#team')).not_to_contain_text('@')
    for row in team.all():
        name=row.locator('.teamName')
        expect(name).to_have_css('white-space','nowrap')
        expect(name).to_have_css('text-overflow','ellipsis')
        assert row.get_attribute('title')==name.text_content()
        assert row.locator('svg').bounding_box()["x"]>=row.bounding_box()["x"]>=20
        assert row.evaluate("n=>n.scrollWidth<=n.clientWidth && n.offsetHeight<=44")
    if width in (390,1440):
        assert team.filter(has_text=limit.name).locator('.teamName').evaluate("n=>n.scrollWidth>n.clientWidth")
    reviewer.click()
    expect(p.locator('#send textarea')).to_have_value('@revisor ')
    p.context.close()
    assert not errors,errors
    print('OK responsáveis',width)


def window(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    phone=width<=860
    key=crew.deliver('Convite por e-mail','O convite vale sete dias.')
    member.act("revise",id=key,version=2,text="E os antigos?")
    crew.again(key,3,'Os antigos mantêm o prazo.')
    right=[admin.act("create",text=f"Concluída {n}") for n in range(9)]
    for done in right:
        admin.act("complete",id=done,version=0)
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel,bar,problem=p.locator('dialog'),p.locator('#decide'),p.locator('#problem')
    field=bar.locator('textarea')
    card=p.locator(f'#board [data-open="{key}"]')
    size=dict(x=0,y=0,width=width,height=850) if phone else dict(x=220,y=65,width=1000,height=720)

    def tab(status):
        if phone:
            p.click(f'[role=tab][data-tab={status}]')

    def show():
        card.click()
        expect(panel).to_be_visible()

    tab('review')
    show()
    assert panel.evaluate("node=>node.matches(':modal')&&node.getAttribute('aria-labelledby')==='detail-title'")
    assert panel.evaluate("node=>getComputedStyle(node,'::backdrop').backgroundColor")=='rgba(11, 10, 7, 0.72)'
    assert panel.bounding_box()==size
    panel.get_by_role('button',name='1ª tentativa').click()
    expect(panel.locator('.text')).to_have_text('O convite vale sete dias.')
    assert panel.bounding_box()==size
    bar.get_by_role('button',name='Ver a 2ª proposta').click()
    bar.get_by_role('button',name='Pedir ajuste').click()
    expect(field).to_be_focused()
    assert panel.bounding_box()==size
    for _ in range(14):
        p.keyboard.press('Tab')
        assert p.evaluate("()=>document.activeElement===document.body||!!document.activeElement.closest('dialog')")
    p.locator('#detail-title').focus()
    p.keyboard.press('/')
    expect(p.locator('#detail-title')).to_be_focused()
    expect(p.locator('#clearSearch')).to_be_hidden()
    fits(p)

    field.fill('Falta avisar')
    if not phone:
        for spot in ((100,400),(1300,400),(700,20),(700,830)):
            p.mouse.click(*spot)
            p.wait_for_timeout(50)
            expect(field).to_have_value('Falta avisar')
    p.keyboard.press('Escape')
    p.keyboard.press('Escape')
    expect(panel).not_to_be_visible()
    expect(card).to_be_focused()
    show()
    expect(field).to_have_count(0)
    bar.get_by_role('button',name='Pedir ajuste').click()
    p.keyboard.press('Escape')
    expect(field).to_have_count(0)
    expect(panel).to_be_visible()
    held=[]
    p.route('**/api/commands',lambda route:held.append(route))
    bar.get_by_role('button',name='Pedir ajuste').click()
    field.fill('Enviando devagar')
    bar.get_by_role('button',name='Enviar ajuste').click()
    for _ in range(3):
        p.keyboard.press('Escape')
        if not phone:
            p.mouse.click(100,400)
    expect(field).to_have_value('Enviando devagar')
    held[0].abort()
    expect(problem).not_to_be_empty()
    expect(p.locator('#toast')).to_be_hidden()
    p.unroute('**/api/commands')
    expect(field).to_have_value('Enviando devagar')
    bar.get_by_role('button',name='Cancelar').click()
    p.keyboard.press('Escape')
    expect(panel).not_to_be_visible()

    if not phone:
        for spot in ((100,400),(1300,400),(700,20),(700,830)):
            show()
            p.mouse.move(600,400)
            p.mouse.down()
            p.mouse.move(*spot)
            p.mouse.up()
            p.mouse.move(*spot)
            p.mouse.down()
            p.mouse.move(600,400)
            p.mouse.up()
            p.wait_for_timeout(50)
            expect(panel).to_be_visible()
            p.mouse.click(*spot)
            expect(panel).not_to_be_visible()
            expect(card).to_be_focused()
        edge=p.locator('.done .card').first
        box=edge.bounding_box()
        p.mouse.dblclick(box["x"]+box["width"]-20,box["y"]+20)
        p.wait_for_timeout(200)
        expect(panel).to_be_visible()
        p.click('#close')

    tab('done')
    p.locator('.done .colMoreBtn').click()
    column=p.locator('.column.done')
    last=column.locator('.card').last
    last.focus()
    column.evaluate("node=>node.scrollTop=150")
    place=column.evaluate("node=>node.scrollTop")
    assert place>0
    for close in (lambda:p.click('#close'),lambda:p.keyboard.press('Escape')):
        last.evaluate("node=>node.focus({preventScroll:true})")
        p.keyboard.press('Enter')
        expect(panel).to_be_visible()
        after_update(p,lambda:member.act("message",text="Conversa em paralelo"))
        close()
        expect(last).to_be_focused()
        assert column.evaluate("node=>node.scrollTop")==place

    tab('review')
    show()
    after_update(p,lambda:member.act("approve",id=key,version=5))
    expect(bar.locator('p')).to_have_text('Concluída hoje')
    expect(bar.get_by_role('button')).to_have_text(['Editar'])
    expect(p.locator('.review .card')).to_have_count(0)
    p.click('#close')
    if phone:
        expect(p.locator('main')).to_be_focused()
        tab('done')
    else:
        expect(p.locator('.done .card').first).to_be_focused()
        expect(p.locator('.done .card').first).to_have_attribute('data-open',key)
    p.reload()
    tab('done')
    oldest=p.locator(f'.done [data-open="{right[0]}"]')
    expect(oldest).to_have_count(0)
    if phone:
        p.click('#openSearch')
    p.fill('#search','Concluída 0')
    oldest.click()
    expect(panel).to_be_visible()
    p.evaluate("()=>{const box=document.querySelector('#search');box.value='';box.dispatchEvent(new Event('input'))}")
    expect(oldest).to_have_count(0)
    p.click('#close')
    expect(p.locator('main')).to_be_focused()

    other=crew.deliver('Boleto em segunda via','Sai em PDF.')
    for n in range(30):
        member.act("message",text=f"Conversa {n}")
    p.click('.dock [data-view=chat]' if phone else 'aside [data-channel]')
    row=p.locator('#messages article').filter(has_text='Sai em PDF.')
    link=row.get_by_role('button',name=other)
    link.focus()
    messages=p.locator('#messages')
    messages.evaluate("node=>node.scrollTop+=7")
    place=messages.evaluate("node=>node.scrollTop")
    closes=[lambda:p.click('#close'),lambda:p.keyboard.press('Escape')]+([] if phone else [lambda:p.mouse.click(100,400)])
    for number,close in enumerate(closes):
        link.evaluate("node=>node.focus({preventScroll:true})")
        p.keyboard.press('Enter')
        expect(panel).to_be_visible()
        expect(p.locator('#shell')).to_have_attribute('data-view','chat')
        if not number:
            member.act("revise",id=other,version=2,text="Falta o código")
            expect(bar).to_contain_text('Na fila')
        close()
        expect(panel).not_to_be_visible()
        expect(link).to_be_focused()
        assert messages.evaluate("node=>node.scrollTop")==place

    link.evaluate("node=>node.click()")
    p.route('**/api/state**',lambda route:route.fulfill(status=500,json=dict(error='O servidor está ocupado.')))
    member.act("message",text="Aviso que falha")
    expect(problem).to_have_text('O servidor está ocupado.')
    expect(p.locator('#toast')).to_be_hidden()
    p.unroute('**/api/state**')
    p.context.close()
    assert not errors,errors
    print('OK modal',width)


def sheet(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    phone=width<=860
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel=p.locator('dialog')
    bar=p.locator('#decide')
    title=p.locator('#detail-title')
    problem=p.locator('#problem')
    approve=bar.get_by_role('button',name='Aprovar e concluir')
    adjust=bar.get_by_role('button',name='Pedir ajuste')
    body=panel.locator('.body')
    text=panel.locator('.text').last

    def tab(status):
        if phone:
            p.click(f'[role=tab][data-tab={status}]')

    def opening(key):
        return p.locator(f'#board [data-open="{key}"]').first

    def show(key,status='review'):
        if panel.is_visible():
            p.click('#close')
        tab(status)
        opening(key).click()
        expect(p.locator('#ref')).to_have_text(key)

    def live(action):
        after_update(p,action)

    mock.plan='Passo do plano.\n'*200
    plan=admin.act("create",text="Planejar a migração",tag="Engenharia")
    admin.act("start",id=plan,version=0,agent="GrokBot")
    tab('review')
    p.locator('.review .card').filter(has_text=plan).click()
    del mock.plan
    expect(title).to_be_focused()
    expect(panel).to_contain_text('Proposta de Grok')
    expect(panel).to_contain_text('Ana pediu um plano ao Grok')
    expect(bar.get_by_role('button',name='Ver restante')).to_be_visible()
    expect(approve).to_have_count(0)
    expect(adjust).to_be_visible()
    assert not p.evaluate(OVERFLOW)
    assert panel.evaluate("node=>node.matches(':modal')")
    assert panel.bounding_box()==(dict(x=0,y=0,width=width,height=850) if phone else dict(x=220,y=65,width=1000,height=720))
    bar.get_by_role('button',name='Ver restante').click()
    moved=body.evaluate("node=>[node.scrollTop,node.clientHeight]")
    assert abs(moved[0]-(moved[1]-60))<=1,moved
    expect(approve).to_have_count(0)
    live(lambda:member.act("message",text="Durante a leitura"))
    assert body.evaluate("node=>node.scrollTop")==moved[0]
    bar.get_by_role('button',name='Ver restante').focus()
    reached=p.evaluate("""()=>{
      const find=name=>document.querySelector(`#decide [data-act=${name}]`)
      for(let i=0;i<40&&find('rest');i++)find('rest').click()
      find('approve').click()
      const body=document.querySelector('dialog .body').getBoundingClientRect()
      return document.querySelector('#proposalEnd').getBoundingClientRect().top<=body.bottom+8
    }""")
    assert reached
    expect(approve).to_be_focused()
    p.wait_for_timeout(300)
    assert admin.task(plan)["status"]=="review"
    p.click('#close')
    show(plan)
    expect(approve).to_be_visible()

    first=crew.deliver('Convite por e-mail','O convite vale sete dias.')
    second=crew.deliver('Exportação em CSV','Incluí a marca no começo do arquivo.')
    p.wait_for_timeout(700)
    approve.click()
    expect(bar).to_contain_text('Plano aceito · sem execução')
    expect(p.locator('#ref')).to_have_text(plan)
    following=bar.get_by_role('button',name='Próxima em revisão')
    expect(following).to_be_focused()
    following.press('Enter')
    expect(p.locator('#ref')).to_have_text(second)
    expect(title).to_be_focused()
    p.click('#close')
    expect(opening(second)).to_be_focused()

    show(first)
    p.evaluate("""()=>new MutationObserver(()=>{
      const button=document.querySelector('#decide [data-act=approve]')
      if(button&&!button.tried){button.tried=true;button.click()}
    }).observe(document.querySelector('#decide'),{childList:true})""")
    member.act("revise",id=first,version=2,text="E os antigos?")
    expect(panel).to_contain_text('Ajuste pedido por Bia')
    expect(panel.locator('.text.old')).to_have_text('O convite vale sete dias.')
    expect(bar).to_contain_text('Na fila há instantes')
    crew.again(first,3,'Os antigos mantêm o prazo.')
    expect(text).to_have_text('Os antigos mantêm o prazo.')
    expect(approve).to_be_visible()
    assert approve.evaluate("node=>node.tried")
    p.wait_for_timeout(300)
    assert admin.task(first)["status"]=="review"
    expect(panel.locator('.asked')).to_have_text('Bia pediu ajuste: “E os antigos?”')

    panel.get_by_role('button',name='1ª tentativa').click()
    expect(text).to_have_text('O convite vale sete dias.')
    expect(bar).to_contain_text('Tentativa anterior')
    expect(bar.get_by_role('button')).to_have_count(1)
    expect(bar).not_to_have_class(re.compile(r"\bwait\b"))
    bar.get_by_role('button',name='Ver a 2ª proposta').click()
    expect(text).to_have_text('Os antigos mantêm o prazo.')
    expect(approve).to_be_visible()

    adjust.click()
    field=p.locator('#decide textarea')
    expect(field).to_be_focused()
    bar.get_by_role('button',name='Enviar ajuste').click()
    expect(field).to_be_focused()
    assert admin.task(first)["status"]=="review"
    field.fill('Falta avisar')
    field.evaluate("node=>node.setSelectionRange(2,5)")
    live(lambda:member.act("message",text="Mensagem de outra pessoa"))
    expect(field).to_have_value('Falta avisar')
    expect(field).to_be_focused()
    assert field.evaluate("node=>[node.selectionStart,node.selectionEnd]")==[2,5]
    expect(problem).to_be_empty()
    live(lambda:member.act("revise",id=first,version=5,text="Outro pedido"))
    expect(problem).to_have_text('A tarefa mudou em outra janela. Abra de novo antes de decidir.')
    expect(field).to_have_value('Falta avisar')
    expect(text).to_have_text('Os antigos mantêm o prazo.')
    assert not p.evaluate(OVERFLOW)
    live(lambda:crew.again(first,6,'Aviso incluído.'))
    expect(opening(first).filter(has_text='3ª proposta')).to_have_count(1)
    bar.get_by_role('button',name='Enviar ajuste').click()
    expect(problem).to_contain_text('Confira o histórico')
    expect(field).to_have_value('Falta avisar')
    assert len(admin.task(first)["history"])==8
    field.press('Escape')
    expect(field).to_have_count(0)
    expect(panel).to_be_visible()
    expect(problem).to_be_empty()
    expect(panel).to_contain_text('Outro pedido')
    p.keyboard.press('Escape')
    expect(panel).not_to_be_visible()

    show(second)
    adjust.click()
    field.fill('Texto que não pode sumir')
    hold_adjustment(p,crew,second,2)
    expect(problem).to_contain_text('A tarefa mudou')
    expect(field).to_be_visible()
    expect(field).to_have_value('Texto que não pode sumir')
    crew.again(second,3,'Segunda versão.')
    p.wait_for_timeout(200)
    expect(field).to_have_value('Texto que não pode sumir')
    show(second)
    expect(text).to_have_text('Segunda versão.')
    expect(field).to_have_value('Texto que não pode sumir')
    bar.get_by_role('button',name='Enviar ajuste').click()
    expect(panel).to_contain_text('Ajuste pedido por Ana')
    assert admin.task(second)["history"][-1]["note"]=='Texto que não pode sumir'
    crew.again(second,6,'Terceira versão.')
    expect(text).to_have_text('Terceira versão.')
    expect(approve).to_be_visible()
    p.wait_for_timeout(700)
    p.route('**/api/state**',lambda route:route.abort())
    member.act("revise",id=second,version=8,text="Ainda falta")
    crew.again(second,9,'Quarta versão.')
    p.wait_for_timeout(300)
    expect(text).to_have_text('Terceira versão.')
    p.unroute('**/api/state**')
    approve.click()
    expect(problem).to_contain_text('A tarefa mudou')
    expect(text).to_have_text('Quarta versão.')
    assert admin.task(second)["status"]=="review"

    for n in range(16):
        admin.act("create",text=f"Item da fila {n}")
    p.click('#close')
    tab('queued')
    queued=p.locator('.queued .card')
    expect(queued).to_have_count(16)
    column=p.locator('.column.queued')
    column.evaluate("node=>node.scrollTop=300")
    place=column.evaluate("node=>node.scrollTop")
    assert place>0
    card=queued.nth(9)
    card.focus()
    place=column.evaluate("node=>node.scrollTop")
    card.press('Enter')
    expect(title).to_be_focused()
    p.click('#close')
    expect(card).to_be_focused()
    assert column.evaluate("node=>node.scrollTop")==place
    card.press('Enter')
    p.keyboard.press('Escape')
    expect(card).to_be_focused()
    assert column.evaluate("node=>node.scrollTop")==place

    card.click()
    planning=p.locator('#ref').inner_text()
    expect(panel).to_contain_text('O título e o último ajuste vão para o provedor. Pode ter custo.')
    mock.outcome='failed'
    p.get_by_role('button',name='Pedir plano ao Grok',exact=True).click()
    expect(bar).to_have_text('Em andamento há instantes')
    expect(bar.get_by_role('button')).to_have_count(0)
    failure=panel.locator('section').filter(has_text='O plano não saiu')
    expect(failure).to_contain_text('Tarefa interrompida ou recusada no OpenBot')
    mock.outcome='completed'
    expect(panel.locator('.history')).to_contain_text('Ana pediu um plano ao Grok')
    expect(panel.locator('.history')).to_contain_text('Grok não conseguiu concluir')
    p.get_by_role('button',name='Passar para @editor',exact=True).click()
    expect(bar).to_contain_text('Com @editor há instantes')
    expect(panel.locator('.history q')).to_contain_text('Tarefa interrompida')
    expect(panel.locator('.history')).to_contain_text('Ana passou para @editor')
    assert admin.task(planning)["agent"]=="@editor"

    channel=admin.post("channels",action="create",name="produto")["id"]
    other=lambda text:member.act("message",channelId=channel,text=text)
    other('Pedido em outro canal')
    source=admin.send(f"state?channel={channel}")["messages"][-1]["id"]
    for n in range(30):
        other(f"Conversa {n}")
    origin=member.act("create",source=source)
    def follow():
        show(origin,'queued')
        expect(panel.locator('.history')).to_contain_text('Bia pediu em #produto')
        panel.get_by_role('button',name='#produto').click()
    expect(p.locator('.queued').locator(f'[data-open="{origin}"]')).to_have_count(1)
    follow()
    expect(p.locator('#channelName')).to_have_text('#produto')
    row=p.locator(f'#message-{source}')
    expect(row).to_contain_text('Pedido em outro canal')
    expect(row).to_be_focused()
    expect(panel).not_to_be_visible()
    assert row.evaluate("node=>{const a=node.getBoundingClientRect(),b=node.parentElement.getBoundingClientRect();return a.top>=b.top&&a.bottom<=b.bottom}")
    row.get_by_role('button',name=origin).click()
    expect(title).to_have_text('Pedido em outro canal')
    if width==1440:
        expect(p.locator('#chat')).to_be_visible()
        expect(p.locator('#shell')).to_have_attribute('data-view','chat')
        expect(p.locator('.review .card').first).to_be_visible()
    assert not p.evaluate(OVERFLOW)
    p.click('#close')
    expect(row.get_by_role('button',name=origin)).to_be_focused()
    for n in range(75):
        other(f"Mais conversa {n}")
    p.click('.dock [data-view=board]' if phone else 'aside [data-view=board]')
    follow()
    expect(title).to_have_text('Conversa')
    expect(panel.locator('article')).to_contain_text('Pedido em outro canal')
    assert panel.evaluate("node=>node.matches(':modal')")
    p.click('#close')
    p.click('.dock [data-view=board]' if phone else 'aside [data-view=board]')
    admin.post("channels",action="remove",id=channel)
    expect(p.locator('#channels')).not_to_contain_text('produto')
    show(origin,'queued')
    expect(panel.locator('.history li').first).to_have_text(re.compile(r'^Bia pediu, \d\d:\d\d$'))
    expect(panel.locator('.history button')).to_have_count(0)

    late=crew.deliver('Resposta atrasada','O texto que tem de ficar na tela.')
    def visit(view):
        if phone and view!='board':
            p.click('#menu')
        p.click(('.dock' if phone and view=='board' else 'aside')+f' [data-view={view}]')
    p.click('#close')
    visit('agents')
    p.get_by_role('button',name='Gerenciar',exact=True).click()
    p.get_by_role('button',name='Permissões',exact=True).click()
    held=[]
    p.route('**/api/bots',lambda route:held.append(route))
    p.get_by_role('button',name='Salvar permissões').click()
    p.click('#close')
    visit('board')
    show(late)
    assert len(held)==1
    after_update(p,held[0].continue_)
    p.unroute('**/api/bots')
    p.wait_for_timeout(200)
    expect(panel).to_be_visible()
    expect(text).to_have_text('O texto que tem de ficar na tela.')
    p.click('#close')
    expect(panel).not_to_be_visible()
    visit('agents')
    expect(p.locator('#settings')).to_be_visible()
    visit('board')
    if width==1440:
        p.click('aside [data-channel]')
        opening(late).click()
        adjust.click()
        field.fill('Ajuste ao lado da conversa')
        p.click('#close')
        p.locator('#send textarea').press('Escape')
        opening(late).click()
        expect(field).to_have_value('Ajuste ao lado da conversa')
        bar.get_by_role('button',name='Cancelar').click()
        expect(field).to_have_count(0)
        p.click('#close')
        visit('board')

    def linked(route):
        answer=route.fetch()
        data=answer.json()
        for task in data['tasks']:
            task.update(url='https://github.com/seatrunk/piloto/pull/7',tag='Engenharia')
        route.fulfill(response=answer,json=data)
    p.route('**/api/state**',linked)
    p.set_viewport_size(dict(width=360,height=800))
    p.reload()
    p.click('[role=tab][data-tab=review]')
    p.locator('.review [data-open]').first.click()
    expect(p.locator('#taskLink')).to_be_visible()
    edges=p.evaluate("""()=>[...document.querySelectorAll('dialog .head>*')].map(node=>{
      const range=document.createRange()
      range.selectNodeContents(node)
      const box=node.getBoundingClientRect(),text=range.getBoundingClientRect()
      return [Math.min(box.left,text.left),Math.max(box.right,text.right),box.top,box.bottom]
    })""")
    apart=lambda a,b:a[1]<=b[0] or b[1]<=a[0] or a[3]<=b[2] or b[3]<=a[2]
    assert len(edges)==5 and all(apart(a,b) for n,a in enumerate(edges) for b in edges[:n]) and max(edge[1] for edge in edges)<=360,edges
    expect(p.locator('dialog .head .pill')).to_be_visible()
    p.unroute('**/api/state**')

    for person in (member,crew.viewer):
        q=person.open(browser,width,errors)
        q.goto(url)
        for key,status in ((origin,'queued'),(second,'review')):
            if phone:
                q.click(f'[role=tab][data-tab={status}]')
            q.locator(f'#board [data-open="{key}"]').click()
            expect(q.locator('#ref')).to_have_text(key)
            expect(q.locator('dialog')).not_to_contain_text('Passar para um bot')
            actions=['Editar','Concluir','Pegar'] if status=='queued' else ['Editar','Pedir ajuste','Aprovar e concluir']
            expect(q.locator('#decide').get_by_role('button')).to_have_text(actions if person is member else [])
            q.click('#close')
        q.context.close()
    p.context.close()
    assert not errors,errors
    print('OK folha',width)


def decision(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    phone=width<=860
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel,bar=p.locator('dialog'),p.locator('#decide')
    body,text=panel.locator('.body'),panel.locator('.text').last
    approve=bar.get_by_role('button',name='Aprovar e concluir')
    rest=bar.get_by_role('button',name='Ver restante')

    def tab(status):
        if phone:
            p.click(f'[role=tab][data-tab={status}]')

    def show(key,status='review'):
        if panel.is_visible():
            p.click('#close')
        tab(status)
        p.locator(f'#board [data-open="{key}"]').first.click()
        expect(p.locator('#ref')).to_have_text(key)

    def place():
        return body.evaluate("node=>node.scrollTop")

    def settle():
        p.evaluate("()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))")
        p.wait_for_timeout(100)

    def finish():
        body.evaluate("node=>{node.scrollTop=node.scrollHeight}")
        settle()
        assert place()>0

    def end_in_view():
        return p.evaluate("""()=>{
          const end=document.querySelector('#proposalEnd').getBoundingClientRect().top
          const body=document.querySelector('dialog .body').getBoundingClientRect()
          return end>body.top&&end<=body.bottom+8
        }""")

    key=crew.deliver('Exportação em CSV','Primeira versão.')
    member.act("revise",id=key,version=2,text="Falta a marca")
    version=3
    for _ in range(20):
        member.act("take",id=key,version=version)
        member.act("return",id=key,version=version+1)
        version+=2
    crew.again(key,version,'Segunda versão.')
    version+=2
    expect(p.locator('.review .card')).to_contain_text('2ª proposta')
    show(key)
    expect(approve).to_be_visible()
    finish()
    top=place()
    after_update(p,lambda:member.act("message",text="Conversa em paralelo"))
    settle()
    assert place()==top
    for number,proposal in ((3,'Terceira versão.'),(4,'Quarta versão.\n'*50)):
        finish()
        member.act("revise",id=key,version=version,text="Ainda falta")
        crew.again(key,version+1,proposal)
        version+=3
        expect(panel.get_by_role('button',name=f'{number}ª tentativa')).to_have_attribute('aria-pressed','true')
        expect(text).to_contain_text(proposal[:14])
        settle()
        assert place()==0
        assert text.bounding_box()["y"]<body.bounding_box()["y"]+body.bounding_box()["height"]
    expect(rest).to_be_visible()
    expect(approve).to_have_count(0)
    if phone:
        finish()
        assert not end_in_view()
        expect(rest).to_be_visible()
        expect(approve).to_have_count(0)
        rest.click()
        expect(approve).to_be_visible()
        assert end_in_view()

    def grip():
        body.evaluate("""node=>{
          const words=[...node.querySelectorAll('.text')].at(-1).firstChild,middle=words.length>>1
          getSelection().setBaseAndExtent(words,middle,words,middle+24)
          const box=node.getBoundingClientRect()
          node.scrollTop+=getSelection().getRangeAt(0).getBoundingClientRect().top-box.top-box.height/2
        }""")
        settle()
        assert place()>0
        return held()

    def held():
        return p.evaluate("""()=>{
          const chosen=getSelection()
          return [chosen.toString(),chosen.anchorOffset,chosen.rangeCount?chosen.getRangeAt(0).getBoundingClientRect().top:null]
        }""")

    def same(before):
        settle()
        after=held()
        assert len(before[0])==24 and after[:2]==before[:2] and abs(after[2]-before[2])<=2,(before,after)

    asked=panel.get_by_role('heading',name='Ajuste pedido por')
    first=panel.get_by_role('button',name='1ª tentativa')
    long=lambda name:''.join(f'{name} {n}\n' for n in range(50))
    key=crew.deliver('Leitura sem salto',long('Primeira'))
    member.act("revise",id=key,version=2,text="Falta a fonte")
    crew.again(key,3,long('Segunda'))
    version=5
    expect(p.locator('.review .card').filter(has_text='Leitura sem salto')).to_contain_text('2ª proposta')
    show(key)
    first.click()
    expect(text).to_contain_text('Primeira 0')
    before=grip()
    member.act("revise",id=key,version=version,text="Falta o prazo. "*20)
    expect(asked).to_have_count(1)
    same(before)
    crew.again(key,version+1,long('Terceira'))
    version+=3
    expect(bar).to_contain_text('Ver a 3ª proposta')
    expect(panel.get_by_role('button',name='3ª tentativa')).to_have_count(1)
    expect(asked).to_have_count(0)
    same(before)
    expect(text).to_contain_text('Primeira 0')
    expect(first).to_have_attribute('aria-pressed','true')

    first.focus()
    member.act("revise",id=key,version=version,text="Falta o custo")
    crew.again(key,version+1,long('Quarta'))
    version+=3
    expect(panel.get_by_role('button',name='4ª tentativa')).to_have_count(1)
    expect(first).to_be_focused()
    if width<=860:
        picks=panel.locator('.tries button').all()
        areas=[pick.bounding_box() for pick in picks]
        assert len(areas)==4 and all(area["width"]>=44 and area["height"]>=44 for area in areas),areas
        for n,one in enumerate(areas):
            for two in areas[:n]:
                across=max(one["x"]-two["x"]-two["width"],two["x"]-one["x"]-one["width"])
                down=max(one["y"]-two["y"]-two["height"],two["y"]-one["y"]-one["height"])
                assert max(across,down)>=7.9,(one,two)
        for n,pick in enumerate(picks,1):
            drawing=pick.locator('svg').bounding_box()
            assert (drawing["width"],drawing["height"])==(n*9-2,11),drawing
            assert pick.inner_text()==f'{n}ª'
        gap=first.evaluate("""node=>{
          const lined=[node,...node.querySelectorAll('*')].filter(part=>getComputedStyle(part).boxShadow!=='none')
          const range=document.createRange()
          range.selectNodeContents(node)
          return [lined.length,lined[0].getBoundingClientRect().bottom-range.getBoundingClientRect().bottom,lined[0].getBoundingClientRect().width-range.getBoundingClientRect().width]
        }""")
        assert gap[0]==1 and 0<=gap[1]<=4 and abs(gap[2])<1,gap

    bar.get_by_role('button',name='Ver a 4ª proposta').click()
    expect(text).to_contain_text('Quarta 0')
    expect(text).not_to_have_class(re.compile(r"\bold\b"))
    before=grip()
    member.act("revise",id=key,version=version,text="Falta o risco. "*20)
    expect(asked).to_have_count(1)
    same(before)
    expect(text).to_have_class(re.compile(r"\bold\b"))
    assert asked.bounding_box()["y"]<text.bounding_box()["y"]
    first.focus()
    crew.again(key,version+1,long('Quinta'))
    version+=3
    expect(text).to_contain_text('Quinta 0')
    expect(first).to_be_focused()
    settle()
    assert place()==0

    member.act("revise",id=key,version=version,text="Falta a conclusão")
    expect(asked).to_be_in_viewport()
    settle()
    assert place()==0
    p.click('#close')

    editor=lambda name,**data:call(url,crew.token,name,requestId=f"{name}-{len(data['title'])}",**data)["id"]
    admin.post("bots",action="add",handle="revisor",board=True,platform="MCP")
    member.act("message",text="Pedido por mensagem")
    source=member.send("state")["messages"][-1]["id"]
    for made,status in ((admin.act("create",text="Pedido pelo quadro"),'queued'),(member.act("create",source=source),'queued'),
            (editor("create",title="Pedido de bot"),'queued'),(editor("create",title="Pedido de bot para bot",to="@revisor"),'working')):
        expect(p.locator(f'#board [data-open="{made}"]')).to_have_count(1)
        show(made,status)
        expect(panel.locator('.history li').filter(has_text='pediu em #engenharia')).to_have_count(1)
        expect(panel.locator('.history li')).to_have_count(2 if status=='working' else 1)
    p.click('#close')

    single=crew.deliver('Convite por e-mail','O convite vale sete dias.')
    expect(p.locator('.review .card')).to_have_count(2)
    tab('queued')
    p.wait_for_timeout(700)
    p.evaluate("""key=>{
      document.querySelector('[role=tab][data-tab=review]').click()
      document.querySelector(`.review [data-open="${key}"]`).click()
    }""",single)
    expect(approve).to_be_visible()
    approve.evaluate("node=>node.click()")
    p.wait_for_timeout(300)
    assert admin.task(single)["status"]=="review"
    p.wait_for_timeout(400)
    approve.click()
    expect(bar).to_contain_text('Aprovada e concluída agora')
    assert admin.task(single)["status"]=="done"
    p.click('#close')

    plan=admin.act("create",text="Planejar a migração",tag="Engenharia")
    for version,opening in ((0,'Primeiro plano. '),(3,'Segundo plano. ')):
        mock.plan=opening*70
        admin.act("start",id=plan,version=version,agent="GrokBot")
        for _ in range(100):
            if admin.task(plan)["status"]=="review":
                break
            p.wait_for_timeout(50)
        if not version:
            admin.act("revise",id=plan,version=2,text="Falta o prazo")
    del mock.plan
    p.click('.dock [data-view=chat]' if phone else 'aside [data-channel]')
    rows=p.locator('#messages article')
    old,new=rows.filter(has_text='Primeiro plano.'),rows.filter(has_text='Segundo plano.')
    old.get_by_role('button',name='Ler tudo').click()
    expect(text).to_contain_text('Primeiro plano.')
    expect(bar).to_contain_text('Tentativa anterior')
    expect(bar).not_to_have_class(re.compile(r"\bwait\b"))
    expect(bar.get_by_role('button')).to_have_text(['Ver a 2ª proposta'])
    p.click('#close')
    for opener in (old.get_by_role('button',name=plan),new.get_by_role('button',name='Ler tudo')):
        opener.click()
        expect(text).to_contain_text('Segundo plano.')
        expect(bar).to_contain_text('Aguardando decisão')
        expect(bar).to_have_class(re.compile(r"\bwait\b"))
        p.click('#close')
    admin.act("revise",id=plan,version=5,text="Falta o responsável")
    mock.plan='Terceiro plano.\n'*100
    admin.act("start",id=plan,version=6,agent="GrokBot")
    rows.filter(has_text='Terceiro plano.').get_by_role('button',name='Ler tudo').click()
    expect(text).to_contain_text('Terceiro plano.')
    expect(rest).to_be_visible()
    expect(approve).to_have_count(0)
    for _ in range(20):
        rest.click()
        settle()
        if not rest.count():
            break
    expect(approve).to_be_visible()
    assert end_in_view()
    del mock.plan
    p.context.close()
    assert not errors,errors
    print('OK decisão',width)


def mentions(browser,url,width):
    errors=[]
    admin=Person(url,"Ana")
    member=Person(url,"Lia.S",admin.post("invite")["code"])
    phone=width<=860
    p=admin.open(browser,width,errors)
    p.goto(url)
    if phone:
        p.click('#menu')
    add=p.locator('#addChannel')
    expect(add).to_have_role('button')
    expect(add).to_have_css('text-decoration-line','none')
    assert add.evaluate("e=>getComputedStyle(e).backgroundColor!=='rgba(0, 0, 0, 0)'")
    p.click('[data-lang="en"]')
    expect(add).to_have_text('New channel')
    expect(p.locator('#team svg[aria-label="Person"]')).to_have_count(2)
    expect(p.locator('#addMention')).to_have_attribute('aria-label','Mention a person, bot or squad')
    p.click('[data-lang="pt"]')
    expect(add).to_have_text('Novo canal')
    add.click()
    p.get_by_label('Nome do canal').fill('Produto')
    p.locator('#decide .main').click()
    expect(p.locator('#channelName')).to_have_text('#produto')
    channel=admin.send('state')['channels'][1]['id']
    box=p.locator('#send textarea')
    p.click('#addMention')
    expect(p.locator('#suggestions [role=option]')).to_have_count(1)
    expect(p.locator('#suggestions')).to_contain_text('@Lia.S')
    box.fill('Olá @lia.')
    box.press('Tab')
    expect(box).to_have_value('Olá @Lia.S ')
    box.press('Enter')
    expect(p.locator('#messages mark')).to_have_text('@Lia.S')
    expect(p.locator('#messages .receipt')).to_have_count(0)
    if phone:
        p.click('#menu')
    p.locator('#team .teamLine').filter(has_text='Lia.S').click()
    expect(box).to_have_value('@Lia.S ')
    p.click('.dock [data-view=board]' if phone else 'aside [data-view=board]')
    member.act("message",text="Oi @ANA, @Ana.")
    member.act("message",text="Outra @Ana!",channelId=channel)
    expect(p).to_have_title('(2) Tarefas, Maracujá Core')
    p.reload()
    expect(p).to_have_title('(2) Tarefas, Maracujá Core')
    other=p.context.new_page()
    other.goto(url)
    expect(other).to_have_title('(2) Tarefas, Maracujá Core')
    if phone:
        p.click('#menu')
    expect(p.locator('#channels [data-count="1"]')).to_have_count(2)
    p.bring_to_front()
    p.click('aside [data-channel="1"]')
    expect(p.locator('#messages mark.me')).to_have_text(['@ANA','@Ana'])
    expect(p).to_have_title('(1) #engenharia, Maracujá Core')
    expect(other).to_have_title('(1) Tarefas, Maracujá Core')
    other.close()
    # Headless tabs stay visible. Simulate a hidden tab, then dispatch its return.
    p.evaluate("Object.defineProperty(document,'hidden',{value:true,configurable:true})")
    member.act("message",text="Voltou @Ana?")
    expect(p).to_have_title('(2) #engenharia, Maracujá Core')
    p.evaluate("delete document.hidden;document.dispatchEvent(new Event('visibilitychange'))")
    expect(p).to_have_title('(1) #engenharia, Maracujá Core')
    if phone:
        p.click('#menu')
    p.click(f'aside [data-channel="{channel}"]')
    expect(p).to_have_title('#produto, Maracujá Core')
    expect(p.locator('#messages mark.me')).to_have_text('@Ana')
    # Seeing the end of a long message doesn't mean the mention itself was visible.
    member.act("message",text="@Ana confira"+("\nlinha"*72),channelId=channel)
    expect(p).to_have_title('(1) #produto, Maracujá Core')
    p.click('#toMention')
    expect(p).to_have_title('#produto, Maracujá Core')
    if width==1440:
        p.click('aside [data-view=board]')
        member.act("message",text="Antiga @Ana")
        for i in range(100):
            member.act("message",text=f"Outra mensagem {i}")
        expect(p).to_have_title('(1) Tarefas, Maracujá Core')
        p.click('aside [data-channel="1"]')
        expect(p.locator('#messages article')).to_have_count(100)
        p.click('#toMention')
        expect(p.locator('dialog .msg')).to_contain_text('Antiga @Ana')
        expect(p).to_have_title('#engenharia, Maracujá Core')
        p.click('#close')
    assert not p.evaluate(OVERFLOW)
    p.context.close()
    assert not errors,errors
    print('OK menções',width)


def squads(browser,url,width):
    errors=[]
    admin=Person(url,"Ana")
    handles=["editor","bots-qa"]
    for handle in handles:
        admin.post("bots",action="add",handle=handle,platform="MCP",board=False)
    for name in ["bots","Editor","Revisão de código"]:
        admin.post("projects",action="squad",name=name,handles=handles)
    p=admin.open(browser,width,errors)
    p.goto(url)
    to_chat(p)
    box=p.locator('#send textarea')
    box.fill('confiram')
    visit(p,'agents')
    p.get_by_role('button',name='Mencionar equipe bots',exact=True).click()
    expect(box).to_have_value('@bots confiram')
    expect(box).to_be_focused()
    box.press('Enter')
    expect(p.locator('#messages mark')).to_have_text('@bots')
    expect(p.locator('#messages .receipt')).to_have_count(2)
    box.fill('Oi @bots')
    options=p.locator('#suggestions [role=option]')
    expect(options.first).to_contain_text('Equipe')
    box.press('Tab')
    expect(box).to_have_value('Oi @bots ')
    box.fill('Oi @BOTS.')
    box.press('Enter')
    expect(p.locator('#messages mark').last).to_have_text('@BOTS')
    expect(p.locator('#messages .receipt')).to_have_count(4)
    p.click('#addMention')
    options.filter(has_text='@bots').filter(has_text='Equipe').click()
    expect(box).to_have_value('@bots ')
    box.fill('@revi')
    box.press('Tab')
    expect(box).to_have_value('@"Revisão de código" ')
    box.press('Enter')
    expect(p.locator('#messages mark').last).to_have_text('@"Revisão de código"')
    box.fill('@editor')
    expect(options).to_have_count(2)
    expect(options.first).to_contain_text('@editor')
    options.filter(has_text='Equipe').click()
    expect(box).to_have_value('@"Editor" ')
    box.press('Enter')
    expect(p.locator('#messages .receipt')).to_have_count(8)
    visit(p,'agents')
    Person(url,"Bots",admin.post("invite")["code"])
    expect(cards(p,'Equipes')).to_contain_text(['@"bots"'])
    p.get_by_role('button',name='Mencionar equipe bots',exact=True).click()
    expect(box).to_have_value('@"bots" ')
    box.press('Enter')
    expect(p.locator('#messages .receipt')).to_have_count(10)
    assert not p.evaluate(OVERFLOW)
    p.context.close()
    assert not errors,errors
    print('OK equipes',width)


def chat_parts(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin=crew.admin
    p=admin.open(browser,width,errors)
    p.goto(url)
    p.click('.dock [data-view=chat]' if width<=860 else 'aside [data-channel]')
    p.locator('#addPart').wait_for()
    p.locator('#send textarea').fill('Revisão do pedido')
    p.click('#addPart')
    p.locator('#attachmentOptions').get_by_text('Checklist').click()
    form=p.locator('dialog')
    fields=form.locator('.rich-item input')
    fields.first.fill('Conferir a imagem')
    fields.last.fill('Marcar a reunião')
    form.get_by_text('Enviar lista',exact=True).click()
    tick=p.locator('#messages .checklist input').first
    tick.check()
    expect(p.locator('#messages .part-count')).to_have_text('1 / 2')
    expect(p.locator('#send textarea')).to_have_value('')
    viewer=crew.viewer.open(browser,width,errors)
    viewer.goto(url)
    viewer.click('.dock [data-view=chat]' if width<=860 else 'aside [data-channel]')
    expect(viewer.locator('.checklist input').first).to_be_disabled()
    expect(viewer.locator('#send')).to_be_hidden()
    p.locator('#send textarea').fill('@editor Vamos planejar?')
    p.locator('#send textarea').press('Enter')
    expect(p.locator('#messages')).to_contain_text('Vamos planejar?')
    mid=admin.send('state')['messages'][-1]['id']
    questions=[dict(label="Incluir testes?",type="yesno"),
               dict(label="Qual a prioridade?",type="select",options=["Alta","Normal"]),
               dict(label="Quais telas?",type="checks",options=["Busca","Perfil"]),
               dict(label="Onde testar?",type="multi",options=["Celular","Desktop"]),
               dict(label="O que preservar?",type="text")]
    ask=call(url,crew.token,'send',text='Vamos fechar o plano?',questions=questions,replyTo=mid,requestId="perguntas")["message"]
    expect(form).to_be_visible()
    expect(form.locator('legend')).to_have_count(5)
    expect(viewer.locator('dialog')).not_to_be_visible()
    assert not p.evaluate(OVERFLOW)
    form.get_by_text("Enviar respostas").click()
    expect(form.locator('.field-error:visible')).to_have_count(5)
    form.get_by_text("Não",exact=True).click()
    form.locator('select').select_option('Alta')
    form.get_by_text("Busca",exact=True).click()
    form.get_by_text('Celular',exact=True).click()
    form.get_by_text('Desktop',exact=True).click()
    form.locator('input[maxlength="120"]').fill("Manter a busca no topo")
    form.get_by_text("Mais tarde").click()
    expect(form).not_to_be_visible()
    assert not call(url,crew.token,'inbox')['messages']
    p.locator('#messages .part-button').click()
    expect(form.locator('input[maxlength="120"]')).to_have_value("Manter a busca no topo")
    expect(form.locator('select')).to_have_value("Alta")
    expect(form.locator('input[type=radio]').last).to_be_checked()
    assert not p.evaluate(OVERFLOW)
    form.get_by_text("Enviar respostas").click()
    expect(p.locator('#messages .part-button')).to_have_text("Respondido")
    items=call(url,crew.token,'wakeup')['mentions']
    assert len(items)==1 and items[0]["replyTo"]==ask and items[0]["part"]["answers"]==[False,'Alta',['Busca'],['Celular','Desktop'],'Manter a busca no topo']
    expect(viewer.locator('#messages')).to_contain_text("Manter a busca no topo")
    assert not p.evaluate(OVERFLOW)
    p.locator('#send textarea').fill("Confira o anexo")
    payload=p.evaluate("""()=>{const canvas=document.createElement('canvas');canvas.width=400;canvas.height=200;
        const c=canvas.getContext('2d');c.fillStyle='#ffda47';c.fillRect(0,0,400,200);
        c.fillStyle='#282720';c.font='28px sans-serif';c.fillText('Proposta',40,100);return canvas.toDataURL('image/jpeg').split(',')[1]}""")
    p.locator('#chatImage').set_input_files(dict(name='tela.jpg',mimeType='image/jpeg',buffer=base64.b64decode(payload)))
    expect(form.locator('.preview-picture')).to_be_visible()
    form.locator('.decide .main').click()
    thumb=p.locator('#messages .chat-image img')
    expect(thumb).to_be_visible()
    expect(thumb).to_have_js_property("naturalWidth",400)
    thumb.click()
    expect(form.locator('.zoom-picture')).to_be_visible()
    assert not p.evaluate(OVERFLOW)
    p.keyboard.press('Escape')
    expect(form).not_to_be_visible()
    p.evaluate("()=>{navigator.mediaDevices.getUserMedia=async()=>{throw new DOMException('Denied','NotAllowedError')}}")
    p.click('#recordAudio')
    expect(form.locator('.voice-status')).to_contain_text('Sem acesso')
    p.click('#close')
    # Synthetic local audio. Block model downloads in this offline scenario.
    p.route("**/api/voice/model",lambda route:route.fulfill(status=503,body=""))
    p.evaluate("""()=>{
        window.tracks=[]
        navigator.mediaDevices.getUserMedia=async()=>{
          const ctx=new AudioContext(),dst=ctx.createMediaStreamDestination(),osc=ctx.createOscillator()
          await ctx.resume()
          osc.connect(dst)
          osc.start()
          tracks.push(...dst.stream.getTracks())
          return dst.stream
        }
    }""")
    p.click('#recordAudio')
    expect(form.locator('#stopAudio')).to_be_visible()
    p.keyboard.press('Escape')
    expect(form).not_to_be_visible()
    p.wait_for_function("()=>window.tracks.length>0 && window.tracks.every(t=>t.readyState==='ended')")
    p.click('#recordAudio')
    expect(form.locator('#stopAudio')).to_be_visible()
    p.wait_for_timeout(600)
    p.click('#stopAudio')
    expect(form.locator('.voice-status')).to_contain_text('Transcrição indisponível',timeout=15000)
    assert p.evaluate("tracks.every(t=>t.readyState==='ended')")
    assert not p.evaluate(OVERFLOW)
    form.locator('textarea').fill("Legenda após a gravação")
    assert len(admin.send('state')['messages'])==5
    form.get_by_text('Enviar áudio',exact=True).click()
    expect(p.locator('#messages .chat-audio')).to_be_visible()
    expect(viewer.locator('#messages')).to_contain_text('Legenda após a gravação')
    assert len(admin.send('state')['messages'])==6
    assert not errors,errors
    p.context.close()
    viewer.context.close()
    print('OK chat',width,flush=True)


def talk(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    phone=width<=860
    p=admin.open(browser,width,errors)
    p.goto(url)
    channel='.dock [data-view=chat]' if phone else 'aside [data-channel]'
    p.click(channel)
    box=p.locator('#send textarea')
    rows=p.locator('#messages article')
    panel=p.locator('dialog')
    result=p.locator('#commandResult')
    expect(p.locator('#messages')).to_have_text('Ninguém escreveu aqui ainda. O que for escrito pode virar tarefa.')
    expect(box).to_have_attribute('placeholder','Mensagem' if phone else 'Mensagem em #engenharia')
    field,submit=box.bounding_box(),p.locator('#send .send').bounding_box()
    assert abs(field['y']+field['height']/2-submit['y']-submit['height']/2)<8 and submit['x']>=field['x']+field['width'],(field,submit)

    def say(person,text,**data):
        person.act("message",text=text,**data)
        found=rows.filter(has_text=text).last
        expect(found).to_be_visible()
        return found

    def last(person):
        return person.send("state")["messages"][-1]["id"]

    say(admin,'Primeira fala')
    first=last(admin)
    names=rows.locator('.byline strong')
    expect(p.locator('#messages .day')).to_have_text('Hoje')
    expect(names).to_have_text(['Ana'])
    second=say(admin,'Segunda fala <img src=x>')
    expect(second).to_contain_text('<img src=x>')
    assert p.locator('#messages img').count()==0
    expect(names).to_have_text(['Ana'])
    human=say(member,'Terceira fala')
    expect(names).to_have_text(['Ana','Bia'])
    say(admin,'Quarta fala')
    expect(names).to_have_text(['Ana','Bia','Ana'])
    quoting=say(admin,'Quinta fala',replyTo=first)
    expect(names).to_have_text(['Ana','Bia','Ana','Ana'])
    expect(quoting.locator('.quote')).to_have_text('em resposta a Ana: Primeira fala')

    box.fill('Rascunho')
    tool(p,human,'Responder')
    expect(box).to_be_focused()
    expect(box).to_have_value('Rascunho')
    expect(p.locator('#replying')).to_contain_text('Respondendo a Bia: Terceira fala')
    p.get_by_role('button',name='Cancelar resposta').click()
    expect(p.locator('#replying')).to_be_hidden()
    expect(box).to_have_value('Rascunho')
    box.fill('')

    rows.first.get_by_role('button',name='Responder').focus()
    p.keyboard.press('Tab')
    expect(rows.first.get_by_role('button',name='Criar tarefa')).to_be_focused()
    p.keyboard.press('Tab')
    reach=second.get_by_role('button',name='Responder')
    expect(reach).to_be_focused()
    assert second.locator('.tools').evaluate("node=>getComputedStyle(node).opacity")=='1'
    p.keyboard.press('Enter')
    expect(p.locator('#replying')).to_contain_text('Segunda fala')
    expect(box).to_be_focused()
    box.press('Escape')
    expect(p.locator('#replying')).to_be_hidden()

    tool(p,quoting,'Ver conversa')
    expect(panel.locator('article')).to_have_count(2)
    expect(panel.locator('article').get_by_role('button',name='Responder')).to_have_count(2)
    assert not p.evaluate(OVERFLOW)
    p.locator('#decide').get_by_role('button',name='Responder').click()
    expect(panel).not_to_be_visible()
    expect(p.locator('#replying')).to_contain_text('Quinta fala')
    box.press('Escape')

    key=crew.deliver('Convite por e-mail','O convite vale sete dias.')
    source=rows.filter(has_text='Convite por e-mail')
    expect(source.locator('.tie')).to_have_text(f'Virou {key}, em revisão')
    expect(source.get_by_role('button',name='Criar tarefa')).to_have_count(0)
    given=rows.filter(has_text='O convite vale sete dias.')
    expect(given.locator('.byline')).to_contain_text('Redação')
    expect(given.locator('.byline')).to_contain_text('@editor')
    expect(given.locator('.tie')).to_have_text(f'1ª proposta para {key}, aguardando decisão')
    expect(p.locator('#messages')).not_to_contain_text('Entrega disponível')
    handed=rows.filter(has_text='recebeu a tarefa')
    expect(handed.locator('.tie')).to_contain_text(f'{key}, em revisão')
    receipt=handed.locator('.receipt.pending')
    expect(receipt).to_have_text('@editor: na caixa')
    receipt.click()
    expect(p.locator('#detail-title')).to_have_text('Na caixa')
    expect(panel).to_contain_text('A menção está salva.')
    expect(p.locator('#decide').get_by_role('button',name='Gerenciar bot')).to_be_visible()
    assert not p.evaluate(OVERFLOW)
    p.click('#close')

    given.get_by_role('button',name=key).focus()
    member.act("revise",id=key,version=2,text="E os que já saíram?")
    expect(given.locator('.tie')).to_have_text(f'1ª proposta para {key}')
    expect(given.get_by_role('button',name=key)).to_be_focused()
    expect(source.locator('.tie')).to_have_text(f'Virou {key}, a fazer')
    crew.again(key,3,'Os antigos mantêm o prazo.')
    renewed=rows.filter(has_text='Os antigos mantêm o prazo.')
    expect(renewed.locator('.quote')).to_have_text('em resposta a Bia: E os que já saíram?')
    expect(renewed.locator('.tie')).to_have_text(f'2ª proposta para {key}, aguardando decisão')
    expect(given.locator('.tie')).to_have_text(f'1ª proposta para {key}')
    expect(given.locator('.quote')).to_have_count(0)
    renewed.locator('.quote').click()
    expect(p.locator('#ref')).to_have_text(key)
    p.click('#close')
    expect(renewed.locator('.quote')).to_be_focused()
    tool(p,renewed,'Responder')
    expect(box).to_have_value('@editor ')
    box.press_sequentially('certo')
    p.get_by_role('button',name='Cancelar resposta').click()
    expect(box).to_have_value('certo')
    member.act("approve",id=key,version=5)
    expect(renewed.locator('.tie')).to_have_text(f'2ª proposta para {key}')
    expect(source.locator('.tie')).to_have_text(f'Virou {key}, concluído')

    mock.plan='Passo do plano.\n'*200
    plan=admin.act("create",text="Planejar a migração",tag="Engenharia")
    admin.act("start",id=plan,version=0,agent="GrokBot")
    long=rows.filter(has_text='Passo do plano.')
    expect(long.locator('.byline strong')).to_have_text('Grok')
    del mock.plan
    assert long.locator('p').evaluate("node=>node.clientHeight===6*22&&node.scrollHeight>node.clientHeight")
    long.get_by_role('button',name='Ler tudo').click()
    expect(p.locator('#ref')).to_have_text(plan)
    p.click('#close')
    expect(long.get_by_role('button',name='Ler tudo')).to_be_focused()
    assert not p.evaluate(OVERFLOW)

    box.fill('uma linha')
    small=box.bounding_box()["height"]
    box.fill('\n'.join(str(n) for n in range(12)))
    assert abs(box.bounding_box()["height"]-small-5*22)<1
    p.wait_for_function("()=>{const list=document.querySelector('#messages');return list.scrollHeight-list.scrollTop-list.clientHeight<2}")
    box.fill('')
    for n in range(25):
        admin.act("create",text=f"Item {n}")
    box.fill('/pendencias')
    box.press('Enter')
    expect(result.locator('.shortcutRow')).to_have_count(20)
    expect(box).to_be_focused()
    result.get_by_role('button',name='Ver mais 6').click()
    expect(result.locator('.shortcutRow')).to_have_count(26)
    expect(result.locator('.shortcutRow').nth(20)).to_be_focused()
    expect(result.get_by_role('button',name=re.compile('Ver mais'))).to_have_count(0)
    box.fill('/ajuda')
    box.press('Enter')
    expect(result).to_contain_text('Comece com // para publicar')
    assert not p.evaluate(OVERFLOW)

    q=crew.viewer.open(browser,width,errors)
    q.goto(url)
    q.click(channel)
    expect(q.locator('#locked')).to_have_text('Seu acesso a este projeto é só de leitura.')
    expect(q.locator('#send')).to_be_hidden()
    expect(q.locator('#messages article').first).to_be_visible()
    expect(q.locator('#messages .tools button').filter(has_text=re.compile('Responder|Criar'))).to_have_count(0)
    q.context.close()
    p.context.close()
    assert not errors,errors
    print('OK conversa',width)


MARKS="""()=>[...document.querySelectorAll('#messages article')].map(row=>{
  const body=row.lastElementChild
  const line=[body,...body.querySelectorAll('*')].find(node=>getComputedStyle(node).borderLeftStyle!=='none')||body
  const box=line.getBoundingClientRect(),style=getComputedStyle(line)
  const range=document.createRange()
  const byline=row.querySelector('.byline')
  const name=Math.max(...[...byline.children].map(node=>{
    range.selectNodeContents(node)
    const right=node.getBoundingClientRect().right
    return node.matches('svg')?right:Math.min(right,range.getBoundingClientRect().right)
  }))
  range.selectNodeContents(body.querySelector('p'))
  const quote=body.querySelector('.quote')
  const tools=body.querySelector('.tools'),place=tools&&tools.getBoundingClientRect()
  return {
    tone:row.classList.contains('b'),
    marked:style.borderLeftStyle!=='none',
    edge:style.borderLeftWidth+' '+style.borderLeftColor,
    gap:range.getBoundingClientRect().left-box.left,
    text:range.getBoundingClientRect().left-row.getBoundingClientRect().left,
    right:box.right,
    above:quote&&quote.getBoundingClientRect().top+parseFloat(getComputedStyle(quote).paddingTop)-box.top,
    below:box.bottom-[...body.querySelectorAll('p,.tie')].at(-1).getBoundingClientRect().bottom,
    height:box.height,
    name:box.left-name,
    under:box.top-byline.getBoundingClientRect().bottom,
    open:!!tools&&getComputedStyle(tools).opacity==='1'&&getComputedStyle(tools).position==='static',
    drop:tools&&place.top-box.bottom,
    shift:tools&&place.left-range.getBoundingClientRect().left,
    tools:[...body.querySelectorAll('.tools')].every(node=>node.offsetParent===row)
  }
})"""

EDGES="""rows=>rows.map(row=>[row,...row.querySelectorAll('*')].filter(node=>getComputedStyle(node).borderLeftStyle!=='none').map(node=>node.className+' '+getComputedStyle(node).borderLeftWidth))"""


def replies(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    robot=Person(url,"Grok",admin.post("invite")["code"])
    ana,bia=windows=[person.open(browser,width,errors) for person in (admin,member)]
    for p in windows:
        p.goto(url)
        to_chat(p)

    def row(p,text):
        return p.locator('#messages article').filter(has=p.locator('p',has_text=text))

    def shown(p,text,quote,marked):
        found=row(p,text)
        expect(found).to_have_count(1)
        if quote:
            expect(found.locator('.quote')).to_have_text(quote)
        else:
            expect(found.locator('.quote')).to_have_count(0)
        expect(found.locator('.mine')).to_have_count(1 if marked else 0)
        assert found.evaluate_all(EDGES)==[['mine 2px'] if marked else []],text

    def seen(text,for_ana,for_bia,marked=None):
        shown(ana,text,for_ana,marked is ana)
        shown(bia,text,for_bia,marked is bia)

    def say(person,text,**data):
        person.act("message",text=text,**data)
        return person.send("state")["messages"][-1]["id"]

    def publish(text,**data):
        call(url,crew.token,"send",text=text,requestId=text,**data)

    first=say(admin,'Qual é o prazo?')
    seen('Qual é o prazo?',None,None)
    tool(bia,row(bia,'Qual é o prazo?'),'Responder')
    bia.fill('#send textarea','Sexta-feira.')
    bia.click('#send .send')
    seen('Sexta-feira.','em resposta a você: Qual é o prazo?','em resposta a Ana: Qual é o prazo?',ana)

    asked=say(member,'@editor revisa o texto?')
    publish('Texto revisado.',replyTo=asked)
    seen('Texto revisado.','em resposta a Bia: revisa o texto?','em resposta a você: revisa o texto?',bia)

    say(admin,'Complemento do prazo.',replyTo=first)
    seen('Complemento do prazo.','em resposta a Ana: Qual é o prazo?','em resposta a Ana: Qual é o prazo?')
    say(member,'Ana, bom dia.')
    seen('Ana, bom dia.',None,None)
    publish('@Ana e @Bia, resumo do dia.')
    seen('resumo do dia.',None,None)

    key=crew.deliver('Convite por e-mail','O convite vale sete dias.')
    seen('O convite vale sete dias.',None,None)
    admin.act("revise",id=key,version=2,text="Falta o rodapé.")
    crew.again(key,3,'Rodapé incluído.')
    seen('Rodapé incluído.','em resposta a você: Falta o rodapé.','em resposta a Ana: Falta o rodapé.',ana)
    for p in windows:
        renewed=row(p,'Rodapé incluído.')
        expect(renewed.locator('.tie')).to_have_text(f'2ª proposta para {key}, aguardando decisão')
        expect(renewed.locator('.tie .now')).to_have_css('color','rgb(255, 209, 46)')
        colors=p.locator('#messages .quote').evaluate_all("nodes=>[...new Set(nodes.map(node=>getComputedStyle(node).color))]")
        assert colors==[p.locator('#messages .tie').first.evaluate("node=>getComputedStyle(node).color")],colors

    mock.plan='Passo do plano.'
    plan=admin.act("create",text="Planejar a migração",tag="Engenharia")
    admin.act("start",id=plan,version=0,agent="GrokBot")
    expect(row(ana,'Passo do plano.')).to_have_count(1)
    del mock.plan
    planned=next(m["id"] for m in reversed(admin.send("state")["messages"]) if m["author"]=="GrokBot")
    say(member,'Plano lido.',replyTo=planned)
    third=robot.open(browser,width,errors)
    third.goto(url)
    to_chat(third)
    for p in (ana,bia,third):
        expect(row(p,'Plano lido.').locator('.quote')).to_contain_text('em resposta a Grok: ')
        expect(row(p,'Plano lido.').locator('.mine')).to_have_count(0)
        assert row(p,'Plano lido.').evaluate_all(EDGES)==[[]]
    third.context.close()

    say(admin,'@editor revisa o título?')
    title=admin.send("state")["messages"][-1]["id"]
    say(member,'Um aviso.')
    say(admin,'Outro aviso.')
    say(member,'Título aprovado.',replyTo=title)
    seen('Título aprovado.','em resposta a você: @editor revisa o título?','em resposta a Ana: @editor revisa o título?',ana)

    engineer=admin.post("bots",action="add",handle="assistente-engenharia",displayName="Assistente de Engenharia",board=True,platform="MCP")["token"]
    call(url,engineer,"send",text='Certo.',requestId='certo',replyTo=title)
    seen('Certo.','em resposta a você: @editor revisa o título?','em resposta a Ana: @editor revisa o título?',ana)

    key=crew.deliver('Aviso de férias','Primeira versão.')
    member.act("revise",id=key,version=2,text="Falta a data.")
    crew.again(key,3,'Segunda versão.')
    admin.act("revise",id=key,version=5,text="Falta o saldo.")
    crew.again(key,6,'Terceira versão.')
    seen('Primeira versão.',None,None)
    seen('Segunda versão.','em resposta a Bia: Falta a data.','em resposta a você: Falta a data.',bia)
    seen('Terceira versão.','em resposta a você: Falta o saldo.','em resposta a Ana: Falta o saldo.',ana)

    for p,count in ((ana,5),(bia,2)):
        p.mouse.move(2,2)
        rows=p.evaluate(MARKS)
        marked=[found for found in rows if found["marked"]]
        assert len(marked)==count,rows
        for found in rows:
            assert abs(found["text"]-rows[0]["text"])<.1 and abs(found["right"]-rows[0]["right"])<.1 and found["tools"],(found,rows[0])
        for found in marked:
            assert found["edge"]=='2px rgb(255, 209, 46)' and abs(found["gap"]-12)<.1,found
            assert abs(found["above"])<.1 and abs(found["below"])<.1,found
            assert found["under"]>=-.1 if width<=860 else found["name"]>=8,found
        assert not p.evaluate(OVERFLOW)
    assert {found["tone"] for p in windows for found in p.evaluate(MARKS) if found["marked"]}=={True,False}

    if width<=860:
        for text in ('Certo.','Terceira versão.'):
            touched=row(ana,text)
            place=touched.evaluate("node=>[...document.querySelectorAll('#messages article')].indexOf(node)")
            before=ana.evaluate(MARKS)[place]
            assert before["marked"] and not before["open"],before
            touched.locator('p').click()
            expect(touched).to_have_class(re.compile(r'\bon\b'))
            after=ana.evaluate(MARKS)[place]
            assert after["open"] and after["drop"]>=-.1 and abs(after["shift"])<.1,after
            assert abs(after["height"]-before["height"])<.1 and abs(after["below"])<.1,(before,after)
            assert not ana.evaluate(OVERFLOW)
            touched.locator('p').click()
            expect(touched).not_to_have_class(re.compile(r'\bon\b'))

    kept=[row(ana,'Certo.').element_handle(),row(ana,'Certo.').locator('.mine').element_handle()]
    say(member,'Chegou mais uma fala.')
    expect(row(ana,'Chegou mais uma fala.')).to_have_count(1)
    assert all(node.evaluate("node=>node.isConnected") for node in kept)

    tool(ana,row(ana,'Sexta-feira.'),'Ver conversa')
    context=ana.locator('dialog article')
    expect(context).to_have_count(2)
    expect(context.locator('.quote')).to_have_count(0)
    expect(context.locator('.mine')).to_have_count(0)
    assert context.evaluate_all(EDGES)==[[],[]]
    ana.click('#close')

    n=0
    while admin.send("state")["messages"][0]["id"]<=first:
        say((admin,member)[n%2],f'Fala {n}')
        n+=1
    seen('Sexta-feira.','em resposta a uma mensagem anterior','em resposta a uma mensagem anterior')
    seen('Texto revisado.','em resposta a Bia: revisa o texto?','em resposta a você: revisa o texto?',bia)
    for p in windows:
        assert not p.evaluate(OVERFLOW)
        p.context.close()
    assert not errors,errors
    print('OK respostas',width)


def pages(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin=crew.admin
    owner=Person(url,"Davi",admin.post("invite",proposals=True)["code"])
    phone=width<=860
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel=p.locator('dialog')
    waiting=cards(p,'Pedidos de acesso')
    toast=p.locator('#toast')

    def visit(page,view):
        if phone:
            page.click('#menu')
        page.click(f'aside [data-view={view}]')

    def click(name):
        p.get_by_role('button',name=name,exact=True).click()

    visit(p,'agents')
    expect(cards(p,'Pedidos de acesso')).to_have_count(0)
    expect(cards(p,'Bots conectados')).to_contain_text('MCP')
    expect(cards(p,'Bots conectados')).to_contain_text('Por Ana')
    expect(cards(p,'Bots conectados')).to_contain_text('Ainda não conectou')
    expect(cards(p,'Bots conectados').get_by_role('button')).to_have_text(['Mencionar','Vincular','Remover'])
    if not phone:
        under=p.locator('aside [data-view=board]').bounding_box()
        def outside():
            p.mouse.click(under['x']+5,under['y']+under['height']/2)
            p.wait_for_timeout(100)
            expect(p.locator('#settings')).to_be_visible()
        click('+ Conectar bot')
        provider(p,'OpenBot')
        name=p.get_by_label('Nome de exibição')
        name.fill('Contas a pagar')
        outside()
        expect(panel).to_be_visible()
        expect(name).to_have_value('Contas a pagar')
        name.fill('')
        box=name.bounding_box()
        p.mouse.move(box['x']+20,box['y']+10)
        p.mouse.down()
        p.mouse.move(under['x']+5,under['y']+10)
        p.mouse.up()
        expect(panel).to_be_visible()
        p.get_by_role('checkbox').uncheck()
        outside()
        expect(panel).to_be_visible()
        p.get_by_role('checkbox').check()
        outside()
        expect(panel).not_to_be_visible()
        expect(p.get_by_role('button',name='+ Conectar bot')).to_be_focused()

    for handle,name in (('contas','Contas a pagar'),('notas','Notas fiscais')):
        owner.post("bots",action="request",handle=handle,displayName=name,board=True,platform="Grok Bot")
    expect(waiting).to_have_count(2)
    expect(waiting.filter(has_text='@contas')).to_contain_text('pedido por Davi')
    expect(waiting.filter(has_text='@contas')).to_contain_text('Contas a pagar com canal e tarefas.')
    q=owner.open(browser,width,errors)
    q.goto(url)
    visit(q,'agents')
    expect(cards(q,'Bots conectados').filter(has_text='@contas')).to_contain_text('Aguardando aprovação')
    waiting.filter(has_text='@contas').get_by_role('button',name='Analisar pedido').click()
    expect(p.locator('#decide')).to_contain_text('Aguardando decisão')
    assert not p.evaluate(OVERFLOW)
    click('Recusar')
    expect(toast).to_have_text('Pedido de @contas recusado.')
    expect(waiting).to_have_count(1)
    expect(waiting).to_contain_text('@notas')
    click('Analisar pedido')
    expect(p.get_by_label('Mexer nas tarefas')).not_to_be_checked()
    expect(p.get_by_label('Ver o que veio antes')).not_to_be_checked()
    p.get_by_label('Mexer nas tarefas').uncheck()
    expect(p.get_by_label('Delegar tarefas')).to_be_hidden()
    p.get_by_label('Mexer nas tarefas').check()
    click('Aprovar acesso')
    expect(toast).to_have_text('@notas aprovado. Davi já pode gerar a chave.')
    expect(cards(p,'Pedidos de acesso')).to_have_count(0)
    ready=cards(p,'Bots conectados').filter(has_text='@notas')
    expect(ready).to_contain_text('Aprovado, falta gerar chave')
    expect(ready).to_contain_text('Davi')
    expect(ready).to_contain_text('Canal e tarefas')
    expect(ready.get_by_role('button')).to_have_text(['Cancelar'])
    mine=cards(q,'Bots conectados')
    expect(mine.filter(has_text='@notas').get_by_role('button')).to_have_text(['Gerar chave','Cancelar'])
    expect(mine.filter(has_text='@contas')).to_contain_text('Recusado')
    expect(mine.filter(has_text='@contas').get_by_role('button')).to_have_text(['Dispensar'])
    expect(cards(q,'Pedidos de acesso')).to_have_count(0)
    assert not q.evaluate(OVERFLOW)
    mine.filter(has_text='@notas').get_by_role('button',name='Gerar chave').click()
    expect(q.locator('#detail-title')).to_have_text('Conectar @notas')
    expect(q.locator('#botContact')).to_contain_text('Aguardando contato')
    assert not q.evaluate(OVERFLOW)
    q.context.close()

    q=crew.viewer.open(browser,width,errors)
    q.goto(url)
    visit(q,'agents')
    expect(cards(q,'Bots conectados')).to_have_count(2)
    expect(q.locator('#settings').get_by_role('button')).to_have_count(0)
    q.context.close()

    editor=cards(p,'Bots conectados').filter(has_text='@editor')
    check=p.get_by_role('button',name='Testar conexão com OpenBot')
    probe=p.locator('.planners .row').filter(has_text='OpenBot')
    check.click()
    expect(probe).to_contain_text('Agente autorizado, Editor')
    check.focus()
    after_update(p,lambda:admin.act("message",text="@editor confere?"))
    expect(editor).to_contain_text('1 na caixa')
    expect(check).to_be_focused()
    expect(probe).to_contain_text('Agente autorizado, Editor')
    link=editor.get_by_role('button',name='Vincular')
    link.focus()
    after_update(p,lambda:admin.act("message",text="@editor e agora?"))
    expect(editor).to_contain_text('2 na caixa')
    expect(link).to_be_focused()
    expect(probe).to_contain_text('Agente autorizado, Editor')

    link.click()
    name=p.get_by_label('Nome de exibição')
    name.fill('Nome por salvar')
    click('Remover bot')
    expect(p.locator('#decide')).to_contain_text('Todas as chaves e a memória do bot serão apagadas')
    click('Cancelar')
    expect(name).to_have_value('Nome por salvar')
    click('Trocar chave principal')
    expect(p.locator('#decide')).to_contain_text('A chave principal deixará de funcionar')
    click('Cancelar')
    name.fill('Revisora')
    click('Salvar nome')
    expect(panel).not_to_be_visible()
    expect(editor).to_contain_text('Revisora')

    visit(p,'access')
    expect(cards(p,'Pessoas')).to_have_count(4)
    expect(p.get_by_role('button',name='+ Incluir quem já tem conta')).to_have_count(0)
    cards(p,'Pessoas').filter(has_text='Davi').get_by_role('button').click()
    bots=p.get_by_label('Pode solicitar bots para este projeto')
    expect(bots).to_be_checked()
    p.get_by_role('radio',name='Observador').check()
    expect(bots).to_be_hidden()
    expect(p.get_by_role('button',name='Remover acesso')).to_be_visible()
    p.click('#close')
    for size in (1920,1440,1280,1024,820,390,360):
        p.set_viewport_size(dict(width=size,height=850))
        assert not p.evaluate(OVERFLOW),size
    p.context.close()
    assert not errors,errors
    print('OK páginas',width)


SIZES=(1920,1440,1280,1024,820,390,360)


def fits(p,*sizes):
    before=p.viewport_size
    for size in sizes or SIZES:
        p.set_viewport_size(dict(width=size,height=850))
        assert not p.evaluate(OVERFLOW),(size,p.evaluate(OVERFLOW))
    p.set_viewport_size(before)


def visit(p,view):
    if p.viewport_size["width"]<=860:
        p.click('#menu')
    p.click(f'aside [data-view={view}]')


def outside(p):
    p.mouse.click(5,400)
    p.wait_for_timeout(100)


def check_requests(p,pending,following):
    before=p.viewport_size
    for size in (880,1024,1180):
        p.set_viewport_size(dict(width=size,height=850))
        card=cards(p,pending).first
        expect(card).to_have_css('background-color','rgb(255, 209, 46)')
        a,b=card.bounding_box(),cards(p,following).first.bounding_box()
        assert a["y"]+a["height"]<=b["y"] and a["x"]+a["width"]<=size,(size,a,b)
    p.set_viewport_size(before)


def details(browser,url,width):
    errors=[]
    admin=Person(url,"Ana")
    owner=Person(url,"Davi",admin.post("invite",proposals=True)["code"])
    long=dict(handle="b"*24,displayName="N"*64,board=True,platform="MCP")
    admin.post("bots",action="add",**long)
    admin.post("projects",action="rename",name="P"*48)
    owner.post("bots",action="request",handle="contas",displayName="Contas",board=True,platform="MCP")
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel=p.locator('dialog')
    visit(p,'agents')
    expect(cards(p,'Pedidos de acesso')).to_have_count(1)
    check_requests(p,'Pedidos de acesso','Bots conectados')
    fits(p)
    p.get_by_role('button',name='Analisar pedido').click()
    assert p.locator('.inner').evaluate("node=>getComputedStyle(node).paddingLeft")=='28px'
    p.click('#close')
    p.get_by_role('button',name='Vincular').click()
    p.get_by_role('button',name='Permissões',exact=True).click()
    assert p.locator('.inner').evaluate("node=>getComputedStyle(node).paddingLeft")=='0px'
    p.click('#close')
    if width<=860:
        p.click('#menu')
    edges=p.locator('#team').evaluate("""node=>[...node.querySelectorAll('.teamName,small')].map(item=>
        item.getBoundingClientRect().right)""")
    limit=p.locator('#team').bounding_box()
    assert all(edge<=limit['x']+limit['width']+1 for edge in edges),(edges,limit)
    if width<=860:
        p.click('#menu')
    admin.post("bots",action="approve",handle="contas",board=True,history=False,
        abilities=dict(create=True,delegate=True,submit=True,send=True))
    visit(p,'access')
    p.get_by_role('button',name=re.compile(r'^Histórico \(')).click()
    expect(panel.locator('.logRow').filter(has_text='@contas').first).to_be_visible()
    expect(panel.locator('.logList')).to_contain_text('ermitiu @contas, ')
    expect(panel.locator('.logList')).not_to_contain_text('·')
    fits(p)
    p.click('#close')
    if width>860:
        p.locator('#settings').get_by_role('button',name='+ Convidar',exact=True).click()
        p.get_by_role('button',name='Gerar link').click()
        expect(p.locator('#detail-title')).to_have_text('Convite de uso único')
        outside(p)
        expect(panel).to_be_visible()
        p.keyboard.press('Escape')
        expect(panel).not_to_be_visible()
        visit(p,'agents')
        p.get_by_role('button',name='Vincular').first.click()
        p.get_by_role('button',name='Trocar chave principal').click()
        p.get_by_role('button',name='Confirmar').click()
        expect(panel).to_contain_text('ela aparece só agora.')
        outside(p)
        expect(panel).to_be_visible()
        p.get_by_role('button',name='Concluir').click()
        expect(panel).not_to_be_visible()
    if width==1440:
        crowded(p,url,admin,'@'+long['handle'])
    p.context.close()
    assert not errors,errors
    print('OK acertos',width)


def crowded(p,url,admin,handle):
    wide=Person(url,"W"*32,admin.post("invite")["code"])
    token=admin.post("bots",action="rotate",handle=handle[1:])["token"]
    taken=admin.act("create",text="Tarefa em andamento")
    wide.act("take",id=taken,version=0)
    asked=admin.act("create",text="Tarefa com ajuste")
    admin.act("delegate",id=asked,version=0,agent=handle)
    call(url,token,"submit",id=asked,version=1,text="Pronto.",requestId="pronto")
    wide.act("revise",id=asked,version=2,text="Falta uma parte")
    broad=Person(url,"M"*32,admin.post("invite")["code"])
    channel=admin.send("state")["channelId"]
    panel,box=p.locator('dialog'),p.locator('#send textarea')
    for size in SIZES:
        phone=size<=860
        p.set_viewport_size(dict(width=size,height=850))
        p.goto(url)
        def clean(place):
            found=p.evaluate(OVERFLOW)
            assert not found,(size,place,found)
        def tab(status):
            if phone:
                p.click(f'[role=tab][data-tab={status}]')
        tab('working')
        clean('quadro')
        p.click(f'#board [data-open="{taken}"]')
        expect(p.locator('#decide')).to_contain_text('Com '+wide.name)
        clean('andamento')
        p.click('#close')
        tab('queued')
        p.click(f'#board [data-open="{asked}"]')
        expect(panel).to_contain_text('Ajuste pedido por '+wide.name)
        clean('ajuste')
        p.click('#close')
        if phone:
            p.click('#menu')
            expect(p.locator('#team')).to_contain_text(wide.name)
            clean('menu')
        p.click('.dock [data-view=chat]' if phone else 'aside [data-channel]')
        p.locator(f'#messages [data-open="{taken}"]').first.click()
        expect(p.locator('#decide')).to_contain_text('Com '+wide.name)
        clean('andamento na conversa')
        p.click('#close')
        for person in (wide,broad):
            person.post("typing",channelId=channel)
        expect(p.locator('#typing')).to_contain_text('estão escrevendo')
        assert p.locator('#typing [data-key=verb]').evaluate("node=>node.getBoundingClientRect().right<=node.parentNode.getBoundingClientRect().right")
        clean('escrevendo')
        box.fill('@')
        expect(p.locator('#suggestions')).to_contain_text('N'*64)
        clean('menção')
        box.fill('/agentes')
        box.press('Enter')
        expect(p.locator('#commandResult .shortcutRow')).to_contain_text('N'*64)
        clean('agentes')
        for view in ('agents','access','github'):
            visit(p,view)
            clean(view)


def github(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin=crew.admin
    repo=admin.post("repos",action="connect",repo="seatrunk/piloto",token="test-provider")["id"]
    p=admin.open(browser,width,errors)
    p.goto(url)
    visit(p,'github')
    panel,toast,problem=p.locator('dialog'),p.locator('#toast'),p.locator('#problem')
    waiting=cards(p,'Aprovações pendentes')
    card=cards(p,'Repositórios')

    def click(name):
        p.get_by_role('button',name=name,exact=True).click()

    def live():
        after_update(p,lambda:admin.act("message",text="Conversa em paralelo"))

    expect(cards(p,'Aprovações pendentes')).to_have_count(0)
    expect(card).to_contain_text('Nenhum bot com acesso')
    first,second=[admin.post("repos",action="request",id=repo,kind="issue",title=title,body="linha um\nsha  falso",requestId=title)["id"] for title in ("Primeira","Segunda")]
    expect(waiting).to_have_count(2)
    check_requests(p,'Aprovações pendentes','Serviços')
    fits(p)
    item=waiting.filter(has_text=f'pedido {first} de Ana')
    expect(item).to_contain_text('há instantes')
    item.get_by_role('button',name='Revisar').click()
    expect(p.locator('#ref')).to_have_text(f'seatrunk/piloto, pedido {first}')
    expect(p.locator('#decide')).to_contain_text('Aguardando decisão')
    expect(p.locator('#decide')).to_have_class(re.compile('wait'))
    expect(p.locator('pre')).to_contain_text('Primeira')
    expect(p.locator('#detail .note').first).not_to_contain_text('PR #')
    fits(p)
    click('Recusar')
    expect(toast).to_have_text(f'Pedido {first} recusado.')
    expect(waiting).to_have_count(1)
    expect(waiting).to_contain_text(f'pedido {second} de Ana')

    prompts=[]
    def answer(dialog):
        prompts.append(dialog.type)
        dialog.accept()
    p.on('dialog',answer)
    card.get_by_role('button',name='Abrir repositório').click()
    expect(p.locator('#detail-title')).to_have_text('seatrunk/piloto')
    result=p.locator('.results')
    expect(result).to_contain_text('Revisar fila')
    if width>860:
        assert panel.bounding_box()['width']==804
        outside(p)
        expect(panel).not_to_be_visible()
        card.get_by_role('button',name='Abrir repositório').click()
        expect(result).to_contain_text('Revisar fila')
    fits(p)
    result.locator('.row').evaluate("node=>{node.kept=true}")
    click('Comentar')
    comment=p.get_by_label('Texto')
    comment.fill('Comentário pela metade')
    comment.evaluate("node=>node.setSelectionRange(3,7)")
    p.locator('.body').evaluate("node=>{node.scrollTop=40}")
    top=p.locator('.body').evaluate("node=>node.scrollTop")
    live()
    admin.post("repos",action="hook",id=repo,enabled=True)
    admin.post("repos",action="grant",id=repo,handle="editor",enabled=True,code=True,propose=False)
    expect(panel).to_contain_text('Webhook ativo.')
    expect(panel.locator('.side .row')).to_contain_text('leitura e código')
    expect(card.locator('.chips')).to_contain_text('@editor')
    expect(card).not_to_contain_text('Nenhum bot com acesso')
    assert result.locator('.row').evaluate("node=>node.kept===true")
    expect(comment).to_have_value('Comentário pela metade')
    expect(comment).to_be_focused()
    assert comment.evaluate("node=>[node.selectionStart,node.selectionEnd]")==[3,7]
    assert p.locator('.body').evaluate("node=>node.scrollTop")==top
    expect(p.get_by_role('button',name='Pull requests')).to_have_attribute('aria-pressed','true')
    click('Issues')
    expect(result).to_contain_text('Ajustar a busca')
    expect(comment).to_have_count(0)
    if width>860:
        outside(p)
        expect(panel).to_be_visible()
    click('Pull requests')
    expect(comment).to_have_value('Comentário pela metade')
    click('Mudar acesso de @editor')
    fits(p)
    if width>860:
        outside(p)
        expect(p.locator('#detail-title')).to_have_text('@editor')
        expect(panel).to_be_visible()
    p.get_by_label('Permitir propostas para').check()
    click('Salvar permissões')
    expect(panel.locator('.side .row')).to_contain_text('leitura, código e propostas')
    expect(comment).to_have_value('Comentário pela metade')

    held=[]
    def slow(route):
        if '"commits"' in route.request.post_data:
            held.append(route)
        else:
            route.continue_()
    p.route('**/api/repos',slow)
    click('Commits')
    click('Branches')
    expect(result).to_contain_text('main')
    with p.expect_response('**/api/repos') as late:
        held[0].continue_()
    late.value.body()
    p.wait_for_timeout(100)
    expect(result).to_contain_text('main')
    expect(result).not_to_contain_text('Teste')
    p.unroute('**/api/repos')

    click('Pull requests')
    click('Fazer merge')
    copy=result.get_by_role('button',name='Copiar')
    assert copy.evaluate("""node=>{
      const range=document.createRange()
      range.selectNodeContents(node)
      return range.getClientRects().length
    }""")==1
    def pushed(route):
        response=route.fetch()
        data=response.json()
        for item in data.get('items',[]):
            item['sha']='c'*40
        route.fulfill(response=response,json=data)
    p.route('**/api/repos',pushed)
    click('Issues')
    expect(result).to_contain_text('Ajustar a busca')
    click('Pull requests')
    expect(comment).to_have_value('Comentário pela metade')
    expect(copy).to_have_count(0)
    p.unroute('**/api/repos')

    click('Arquivo')
    path=p.get_by_label('Caminho no repositório')
    click('Abrir arquivo')
    expect(path).to_be_focused()
    path.fill('docs/guia.md')
    p.get_by_label('Branch',exact=True).fill('main')
    with p.expect_request('**/api/repos') as asked:
        click('Abrir arquivo')
    assert asked.value.post_data_json==dict(action='query',id=repo,kind='file',path='docs/guia.md',branch='main')
    expect(result.locator('pre')).to_have_text('texto do arquivo')
    live()
    expect(path).to_have_value('docs/guia.md')
    expect(result.locator('pre')).to_have_text('texto do arquivo')
    assert not prompts,prompts
    fits(p)

    held=[]
    p.route('**/api/repos',lambda route:held.append(route) if route.request.post_data_json.get('kind')=='file' else route.continue_())
    wait=result.locator('.loading')
    def spins():
        wait.scroll_into_view_if_needed()
        p.wait_for_function("([node,before])=>node.innerHTML!==before",arg=[wait.element_handle(),wait.evaluate("node=>node.innerHTML")])
    for still in (False,True):
        click('Abrir arquivo')
        spins()
        if still:
            p.emulate_media(reduced_motion='reduce')
        click('Branches')
        expect(result).to_contain_text('main')
        click('Arquivo')
        expect(wait).to_be_visible()
        if still:
            p.emulate_media(reduced_motion='no-preference')
        spins()
        held.pop().continue_()
        expect(result.locator('pre')).to_have_text('texto do arquivo')
        expect(wait).to_have_count(0)
    p.unroute('**/api/repos')

    sent=[]
    def lose(route):
        data=route.request.post_data_json
        if data['action']=='request':
            sent.append(data)
            if len(sent)==1:
                route.fetch()
                return route.fulfill(status=502,json=dict(error='Resposta perdida.'))
        route.continue_()
    p.route('**/api/repos',lose)
    click('Criar issue')
    p.get_by_label('Título').fill('Busca lenta')
    p.get_by_label('Texto').fill('Detalhes')
    live()
    expect(p.get_by_label('Título')).to_have_value('Busca lenta')
    fits(p)
    click('Enviar para aprovação')
    expect(problem).to_have_text('Resposta perdida.')
    expect(waiting).to_have_count(2)
    click('Enviar para aprovação')
    status=panel.get_by_role('status')
    expect(status).to_have_text(f'Pedido {second+1} enviado para aprovação.')
    expect(problem).to_have_text('')
    click('Criar issue')
    expect(p.get_by_label('Título')).to_have_value('')
    p.get_by_label('Título').fill('Busca lenta')
    p.get_by_label('Texto').fill('Detalhes')
    click('Enviar para aprovação')
    expect(status).to_have_text(f'Pedido {second+2} enviado para aprovação.')
    assert len(sent)==3 and sent[0]==sent[1] and sent[2]['requestId']!=sent[1]['requestId'],sent
    expect(waiting).to_have_count(3)
    p.unroute('**/api/repos')

    click('Trocar segredo')
    expect(p.locator('#detail-title')).to_have_text('Webhook do GitHub')
    if width>860:
        outside(p)
        expect(panel).to_be_visible()
    fits(p)
    click('Concluir')
    expect(panel).not_to_be_visible()

    def leave(action,name):
        held=[]
        p.route('**/api/repos',lambda route:held.append(route) if route.request.post_data_json['action']==action else route.continue_())
        with p.expect_request(lambda r:'/api/repos' in r.url and r.post_data_json['action']==action):
            click(name)
        p.click('#close')
        expect(panel).not_to_be_visible()
        after_update(p,held[0].continue_)
        p.unroute('**/api/repos')
        p.wait_for_timeout(200)

    card.get_by_role('button',name='Abrir repositório').click()
    click('Mudar acesso de @editor')
    leave('grant','Salvar permissões')
    expect(panel).not_to_be_visible()
    card.get_by_role('button',name='Abrir repositório').click()
    leave('hook','Trocar segredo')
    expect(p.locator('#detail-title')).to_have_text('Webhook do GitHub')
    click('Concluir')

    def altered(route):
        response=route.fetch()
        data=response.json()
        data['github']=not data.get('shared')
        git=data['integrations']
        git.update(account=dict(id=1,login='seatrunk',links=1,projects=1),shared=dict(account='seatrunk',slug='exemplo'))
        for item,state in zip(git['queue'],('sending','unknown','pending')):
            item['status']=state
        route.fulfill(response=response,json=data)
    def browse(route):
        data=route.request.post_data_json
        if data['action']=='pick':
            return route.fulfill(json=dict(ticket='exemplo'))
        if data['action']!='browse':
            return route.continue_()
        if not data.get('installation'):
            return route.fulfill(json=dict(installations=[dict(id=1,name='seatrunk')],more=False))
        start=0 if data['page']==1 else 60
        route.fulfill(json=dict(more=data['page']==1,repositories=[dict(id=n+1,name='seatrunk/r'+str(n),private=n%2==0) for n in range(start,start+60)]))
    p.route('**/api/state**',altered)
    p.route('**/api/repos',browse)
    p.reload()
    visit(p,'github')
    expect(waiting.nth(0)).to_contain_text('Enviando ao GitHub')
    expect(waiting.nth(0).get_by_role('button')).to_have_count(0)
    expect(waiting.nth(1).get_by_role('button')).to_have_text(['Verificar'])
    waiting.nth(1).get_by_role('button').click()
    expect(panel).to_contain_text('Envio sem confirmação.')
    expect(p.locator('#decide').get_by_role('button')).to_have_text(['Encerrar'])
    p.click('#close')
    click('Gerenciar conta')
    expect(panel).to_contain_text('1 vínculo em 1 projeto')
    fits(p)
    p.click('#close')
    click('Escolher repositórios')
    boxes=p.locator('.lines input')
    expect(boxes).to_have_count(60)
    p.get_by_label('Filtrar nesta página').fill('r59')
    expect(p.locator('.lines .check:visible')).to_have_count(1)
    p.get_by_label('Filtrar nesta página').fill('')
    for n in range(50):
        boxes.nth(n).check()
    boxes.nth(50).click()
    expect(boxes.nth(50)).not_to_be_checked()
    expect(problem).to_have_text('Selecione até 50 por vez.')
    expect(p.locator('#decide p')).to_have_text('50 selecionados')
    fits(p)
    click('Próxima página')
    expect(p.get_by_label('seatrunk/r60')).to_be_visible()
    expect(p.locator('#decide').get_by_role('button',name='Conectar 50 repositórios')).to_be_enabled()
    if width>860:
        outside(p)
        expect(panel).to_be_visible()
    click('Limpar')
    expect(p.locator('#decide p')).to_have_text('0 selecionados')
    if width>860:
        outside(p)
        expect(panel).not_to_be_visible()
    p.context.close()

    p=admin.open(browser,width,errors)
    def legacy(route):
        response=route.fetch()
        route.fulfill(response=response,json={**response.json(),'github':True})
    p.route('**/api/state**',legacy)
    p.route('**/api/github',lambda route:route.fulfill(json=dict(repo='seatrunk/antigo',items=[dict(number=3,title='Consulta antiga',url='https://github.com/seatrunk/antigo/pull/3')])))
    p.goto(url)
    visit(p,'github')
    p.get_by_role('button',name='Pull requests').click()
    expect(p.locator('dialog')).to_contain_text('seatrunk/antigo, 1 PRs')
    expect(p.get_by_role('link',name='Consulta antiga')).to_have_attribute('href','https://github.com/seatrunk/antigo/pull/3')
    p.context.close()
    assert not errors,errors
    print('OK GitHub',width)


def entrance(browser,url,width):
    errors=[]
    admin=Person(url,"Ana")
    member=Person(url,"Bia",admin.post("invite")["code"])
    ctx=browser.new_context(viewport=dict(width=width,height=850))
    p=ctx.new_page()
    p.set_default_timeout(5000)
    p.on('pageerror',lambda error:errors.append(str(error)))
    p.goto(url)
    title=p.locator('#welcome')
    expect(title).to_have_text('Entrar')
    fits(p)
    p.fill('#username','Ana')
    p.fill('#password','senha-que-nao-existe')
    p.click('#enter')
    expect(p.locator('#login-error')).to_have_text('Login, senha ou convite inválido.')
    p.click('#join')
    expect(title).to_have_text('Entrar com convite')
    expect(p.locator('#login-error')).to_have_text('')
    expect(p.locator('#code')).to_be_visible()
    fits(p)
    p.goto('about:blank')
    p.goto(url+'/#invite='+'0'*64)
    expect(title).to_have_text('Este convite não vale mais')
    expect(p.locator('#hint')).to_have_text('Este convite expirou, foi cancelado ou já foi usado. Peça outro a quem convidou você.')
    expect(p.locator('#login input:visible')).to_have_count(0)
    expect(p.locator('#enter')).to_be_hidden()
    fits(p)
    p.click('#join')
    expect(title).to_have_text('Entrar')
    expect(p.locator('#username')).to_be_visible()
    p.route('**/api/invite/preview',lambda route:route.fulfill(status=503,json=dict(error='O servidor está ocupado.')))
    p.goto('about:blank')
    p.goto(url+'/#invite='+'0'*64)
    expect(title).to_have_text('Não foi possível abrir o convite')
    expect(p.locator('#hint')).to_have_text('O servidor está ocupado.')
    p.unroute('**/api/invite/preview')
    code=admin.post("invite",role="viewer")["code"]
    p.goto('about:blank')
    p.goto(url+'/#invite='+code)
    expect(p.locator('#hint')).to_contain_text('Você foi convidado como observador.')
    fits(p)
    ctx.close()
    admin.post("projects",action="remove",name="Bia")
    p=member.open(browser,width,errors)
    p.goto(url)
    alone=p.locator('#noProject')
    expect(alone).to_contain_text('Nenhum projeto por aqui')
    expect(p.locator('#login')).to_be_hidden()
    fits(p)
    p.goto('about:blank')
    p.goto(url+'/#invite='+code)
    expect(p.locator('#hint')).to_have_text('Você entrou como Bia. Seu acesso será de observador.')
    expect(p.locator('#login input:visible')).to_have_count(0)
    p.goto('about:blank')
    p.goto(url)
    expect(alone).to_be_visible()
    admin.post("projects",action="grant",name="Bia",grant=dict(role="member",proposals=False))
    p.click('#retry')
    expect(p.locator('#shell')).to_be_visible()
    fits(p)
    p.click('.dock [data-view=chat]' if width<=860 else 'aside [data-channel]')
    expect(p.locator('#chat')).to_be_visible()
    fits(p)
    visit(p,'agents')
    fits(p)
    if width<=860:
        p.click('.dock [data-view=board]')
    expect(p.locator('#projectPicker .fruit' if width>860 else '.top>.fruit')).to_be_visible()
    p.context.close()
    if width!=820:
        admin.post("account/email",email="ana@example.org")
        ctx=browser.new_context(viewport=dict(width=width,height=850))
        p=ctx.new_page()
        p.set_default_timeout(5000)
        p.on('pageerror',lambda error:errors.append(str(error)))
        p.goto(url)
        expect(p.locator('#forgot')).to_be_visible()
        p.click('#forgot')
        expect(p.locator('#welcome')).to_have_text('Redefinir senha')
        p.fill('#email','ana@example.org')
        p.click('#enter')
        expect(p.locator('#hint')).to_contain_text('Se o e-mail estiver cadastrado')
        reset_code=re.search(r"#reset=([0-9a-f]{64})",mock.mail["text"])[1]
        p.goto('about:blank')
        p.goto(url+'/#reset='+reset_code)
        expect(p.locator('#welcome')).to_have_text('Nova senha')
        assert reset_code not in p.url
        p.fill('#password','nova-senha-do-navegador')
        p.click('#enter')
        expect(p.locator('#shell')).to_be_visible()
        fits(p)
        ctx.close()
    assert not errors,errors
    print('OK entrada',width)


STIR="""async ms=>{
  const seen=new Set(),watch=new MutationObserver(list=>{for(const item of list){const drawing=item.target.closest('svg');if(drawing)seen.add(drawing)}})
  watch.observe(document.body,{subtree:true,attributes:true,attributeFilter:['d','transform']})
  const frames=window.frames_,start=performance.now()
  await new Promise(done=>setTimeout(done,ms))
  watch.disconnect()
  const places=['dialog','.receipt','#typing','#channels','#team','.byline','#send','#connection','.splash','.brand','.projectPicker','.top','#chat .head','#settings .dashHead','#settings .row','.none','#board h2','.card','#messages']
  return {rate:(window.frames_-frames)/(performance.now()-start)*1000,frames:window.frames_-frames,where:[...new Set([...seen].map(node=>places.find(place=>node.closest(place))||'outro'))].sort()}
}"""
COUNT="window.frames_=0;const next=requestAnimationFrame.bind(window);window.requestAnimationFrame=run=>next(time=>{window.frames_++;run(time)})"


WATCHED="""window.watched=new Set()
const Watcher=IntersectionObserver
window.IntersectionObserver=class extends Watcher{
  observe(node){watched.add(node);super.observe(node)}
  unobserve(node){watched.delete(node);super.unobserve(node)}
}"""
FAST="""window.frames_=0
window.drawn=[]
const beat=1000/144
window.requestAnimationFrame=run=>{
  const due=(Math.floor(performance.now()/beat)+1)*beat,{port1,port2}=new MessageChannel()
  port1.onmessage=()=>{
    if(performance.now()<due)return port2.postMessage(0)
    port1.close()
    window.frames_++
    window.drawn.push(performance.now())
    run(performance.now())
  }
  port2.postMessage(0)
}"""


def stir(p,ms=700):
    return p.evaluate(STIR,ms)


def settled(p,right,ms=700,script=STIR):
    end=time.monotonic()+3
    while True:
        found=p.evaluate(script,ms)
        if right(found):
            return found
        assert time.monotonic()<end,found


def to_chat(p):
    p.click('.dock [data-view=chat]' if p.viewport_size["width"]<=860 else 'aside [data-channel]')


CONTRAST="""()=>{
  const light=text=>{const part=text.match(/[\\d.]+/g).slice(0,3).map(n=>n/255).map(n=>n<=.03928?n/12.92:((n+.055)/1.055)**2.4);return .2126*part[0]+.7152*part[1]+.0722*part[2]}
  const back=node=>{for(;node;node=node.parentElement){const color=getComputedStyle(node).backgroundColor;if(color!=='rgba(0, 0, 0, 0)')return color}}
  return [...document.querySelectorAll('.msg :is(p,mark,strong,small,time,.quote,.tie span,.tie button,.tools button)')].map(node=>{
    const a=light(getComputedStyle(node).color),b=light(back(node))
    return [node.className||node.tagName,(Math.max(a,b)+.05)/(Math.min(a,b)+.05)]
  }).filter(([,ratio])=>ratio<4.5)
}"""


def tones(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    home=admin.send("state")["channelId"]
    other=admin.post("channels",action="create",name="clientes")["id"]
    for person,text in ((admin,'Um'),(member,'Dois')):
        person.act("message",channelId=other,text=text)
    p=admin.open(browser,width,errors)
    p.goto(url)
    to_chat(p)
    rows=p.locator('#messages article')

    def drawn():
        return p.evaluate("()=>[...document.querySelectorAll('#messages article')].map(node=>[Number(node.id.split('-')[1]),getComputedStyle(node).backgroundColor==='rgb(44, 43, 35)'])")

    def say(person,text,**data):
        person.act("message",text=text,**data)
        expect(rows.last).to_contain_text(text)

    say(admin,'Primeira')
    first=drawn()[0][0]
    for person,text,data in ((admin,'Segunda',{}),(admin,'Terceira',dict(replyTo=first)),(member,'Quarta',{}),(member,'Quinta',{}),(admin,'Sexta',{})):
        say(person,text,**data)
    assert [tone for _,tone in drawn()]==[True,True,True,False,False,True],drawn()
    expect(rows.nth(2).locator('.byline strong')).to_have_text('Ana')
    edges=p.evaluate("()=>[document.querySelector('#messages'),...document.querySelectorAll('#messages article')].map(node=>{const box=node.getBoundingClientRect();return [box.left,box.right]})")
    assert all(edge==edges[0] for edge in edges),edges
    joints=p.evaluate("()=>[...document.querySelectorAll('#messages article+article')].map(node=>node.getBoundingClientRect().top-node.previousElementSibling.getBoundingClientRect().bottom)")
    assert all(abs(gap)<.1 for gap in joints),joints
    expect(rows.first.locator('.byline .fruit')).to_have_class('fruit v0')
    expect(rows.nth(3).locator('.byline .fruit')).to_have_class('fruit v1')
    expect(rows.nth(1).locator('.byline .fruit')).to_have_count(0)
    assert rows.first.locator('.byline .fruit').bounding_box()["width"]==22

    crew.deliver('Convite por e-mail','O convite vale sete dias.')
    say(admin,'@editor confere?')
    say(member,'@editor e agora?',replyTo=first)
    assert {tone for _,tone in drawn()}=={True,False} and not p.evaluate(CONTRAST),p.evaluate(CONTRAST)

    before=dict(drawn())
    for n in range(100-len(before)):
        (member if n%2 else admin).act("message",text=f"Fala {n}")
    expect(rows).to_have_count(100)
    held=dict(drawn())
    assert all(held[key]==tone for key,tone in before.items())
    for n,person in enumerate((admin,member,member,admin)):
        say(person,f"Depois {n}")
        now=dict(drawn())
        assert len(now)==100 and all(tone==held[key] for key,tone in now.items() if key in held),n
        held.update(now)
    authors=admin.send("state")["messages"]
    now=dict(drawn())
    for old,new in zip(authors,authors[1:]):
        assert (now[old["id"]]!=now[new["id"]])==(old["author"]!=new["author"]),(old,new)

    for n in range(6):
        if not drawn()[0][1]:
            break
        say(admin,f"Mais {n}")
    assert not drawn()[0][1]
    for channel,count in ((other,2),(home,100)):
        if width<=860:
            p.click('#menu')
        p.click(f'aside [data-channel="{channel}"]')
        expect(rows).to_have_count(count)
        assert [tone for _,tone in drawn()][:1]==[True],channel

    def yesterday(route):
        answer=route.fetch()
        data=answer.json()
        for message in data["messages"][:-1]:
            message["created"]-=864e5
        data["messages"][-1]["author"]=data["messages"][-2]["author"]
        route.fulfill(response=answer,json=data)
    p.route('**/api/state**',yesterday)
    p.reload()
    to_chat(p)
    expect(p.locator('#messages .day')).to_have_count(2)
    day=p.locator('#messages .day').last
    expect(day).to_have_css('background-color','rgba(0, 0, 0, 0)')
    assert day.evaluate("node=>node.nextElementSibling===document.querySelector('#messages').lastElementChild")
    assert drawn()[-1][1]==drawn()[-2][1]
    p.unroute('**/api/state**')

    p.context.close()
    assert not errors,errors
    print('OK tons',width)


def typing(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member,viewer=crew.admin,crew.member,crew.viewer
    crowd=[Person(url,name,admin.post("invite")["code"]) for name in ('Davi','Eva','Gil')]
    phone=width<=860
    here=admin.send("state")["channelId"]
    there=admin.post("channels",action="create",name="clientes")["id"]
    for n in range(40):
        member.act("message",text=f"Conversa {n}")
    p,q=(person.open(browser,width,errors) for person in (admin,member))
    for page in (p,q):
        page.goto(url)
        to_chat(page)
        expect(page.locator('#messages article')).to_have_count(40)
    line,box=p.locator('#typing'),q.locator('#send textarea')
    sent=[]
    q.on('request',lambda r:sent.append((time.monotonic(),r.post_data_json)) if r.url.endswith('/api/typing') else None)
    expect(line).to_be_empty()
    assert line.bounding_box()["height"]==34
    assert line.evaluate("node=>!node.closest('[aria-live],[role=status],[role=alert]')")

    draft=p.locator('#send textarea')
    draft.fill('Meu rascunho')
    draft.evaluate("node=>node.setSelectionRange(2,5)")
    p.locator('#messages').evaluate("node=>node.scrollTop=100")
    where="()=>{const list=document.querySelector('#messages'),field=document.querySelector('#send textarea'),box=list.getBoundingClientRect();return [list.scrollTop,box.top,box.height,field.getBoundingClientRect().top,document.activeElement===field,field.selectionStart,field.selectionEnd,field.value]}"
    place=p.evaluate(where)
    assert place[0]==100 and place[4:]==[True,2,5,'Meu rascunho'],place
    box.press_sequentially('Falta reenviar o de Santos',delay=170,timeout=15000)
    expect(line).to_have_text('Bia está escrevendo')
    expect(line.locator('.fruit')).to_have_class('fruit v1')
    assert line.locator('.fruit').bounding_box()["width"]==24
    assert p.evaluate(where)==place
    assert 'Bia' not in q.locator('#typing').inner_text()
    assert len(sent)>1 and all(b[0]-a[0]>=2.9 for a,b in zip(sent,sent[1:])),sent
    assert sent[0][1]==dict(channelId=here)
    found=stir(p)["where"]
    assert '#typing' in found and not {'#chat .head','#team','.byline','#channels','#send'}&set(found),found
    expect(line).to_be_empty(timeout=7000)
    gone=time.monotonic()-sent[-1][0]
    assert 5.8<gone<7.5,gone
    assert p.evaluate(where)==place

    member.post("typing",channelId=here)
    expect(line).to_have_text('Bia está escrevendo')
    box.press('Enter')
    expect(p.locator('#messages article').last).to_contain_text('Falta reenviar o de Santos')
    expect(line).to_be_empty(timeout=1000)

    member.post("typing",channelId=here)
    expect(line).to_have_text('Bia está escrevendo')
    admin.post("typing",channelId=here)
    crowd[0].post("typing",channelId=here)
    expect(line).to_have_text('Bia e Davi estão escrevendo')
    for person in crowd[1:]:
        person.post("typing",channelId=here)
    expect(line).to_have_text('Bia, Davi e mais 2 estão escrevendo')
    crowd[0].act("message",text="Já foi")
    expect(line).to_have_text('Bia, Eva e mais 1 estão escrevendo')
    fits(p)
    expect(line).to_be_empty(timeout=8000)

    q.reload()
    to_chat(q)
    sent.clear()
    for text in ('   ','/','/resumo'):
        box.fill(text)
    q.wait_for_timeout(200)
    assert not sent,sent
    q.route('**/api/typing',lambda route:route.abort())
    box.fill('//resumo')
    q.wait_for_timeout(200)
    assert len(sent)==1
    expect(q.locator('#toast')).to_be_hidden()
    box.press('Enter')
    expect(p.locator('#messages article').last).to_contain_text('/resumo')
    expect(line).to_be_empty()

    menu=lambda channel:p.locator(f'#channels [data-channel="{channel}"] .fruit')
    crowd[1].post("typing",channelId=there)
    expect(menu(there)).to_have_class('fruit v4')
    expect(menu(here)).to_have_count(0)
    expect(line).to_be_empty()
    if phone:
        p.click('#menu')
    assert '#channels' in stir(p)["where"]
    expect(menu(there)).to_have_count(0,timeout=8000)
    p.click('.dock [data-view=board]' if phone else 'aside [data-view=board]')
    crowd[1].post("typing",channelId=here)
    expect(menu(here)).to_have_count(1)
    to_chat(p)
    expect(menu(here)).to_have_count(0)
    expect(line).to_have_text('Eva está escrevendo')

    v=viewer.open(browser,width,errors)
    v.goto(url)
    to_chat(v)
    asked=[]
    v.on('request',lambda r:asked.append(r.url) if r.url.endswith('/api/typing') else None)
    v.locator('#send textarea').evaluate("node=>{node.value='oi';node.dispatchEvent(new Event('input'))}")
    crowd[2].post("typing",channelId=here)
    expect(v.locator('#typing')).to_contain_text('Gil')
    assert not asked
    for page in (p,q,v):
        page.context.close()
    assert not errors,errors
    print('OK escrevendo',width)


def elsewhere(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin,member=crew.admin,crew.member
    davi,eva=(Person(url,name,admin.post("invite")["code"]) for name in ('Davi','Eva'))
    channels=[admin.post("channels",action="create",name=f"canal-{n}")["id"] for n in range(6)]
    p=admin.open(browser,width,errors)
    p.goto(url)
    to_chat(p)
    asked=[]
    p.on('request',lambda r:asked.append(r.url) if '/api/state' in r.url else None)
    turning=p.locator('#channels .fruit')
    p.wait_for_timeout(500)
    for channel in channels:
        member.post("typing",channelId=channel)
    expect(turning).to_have_count(6)
    asked.clear()
    admin.act("message",text="Uma consulta basta")
    expect(p.locator('#messages article').last).to_contain_text('Uma consulta basta')
    p.wait_for_timeout(500)
    assert len(asked)==1,asked
    expect(turning).to_have_count(0,timeout=8000)
    assert len(asked)==1,asked
    p.context.close()

    there=channels[0]
    for shift in (30_000,-30_000):
        eva.act("message",channelId=there,text="Já volto")
        p=admin.open(browser,width,errors)
        p.add_init_script(f"const now=Date.now;Date.now=()=>now()+({shift})")
        p.goto(url)
        to_chat(p)
        p.wait_for_timeout(300)
        inside=p.locator(f'#channels [data-channel="{there}"]')
        davi.post("typing",channelId=there)
        expect(inside.locator('.fruit')).to_have_class('fruit v3')
        eva.post("typing",channelId=there)
        after_update(p,lambda:davi.act("message",channelId=there,text="Pronto"))
        p.wait_for_timeout(200)
        if width<=860:
            p.click('#menu')
        inside.click()
        expect(p.locator('#messages article').last).to_contain_text('Pronto')
        expect(p.locator('#typing')).to_have_text('Eva está escrevendo',timeout=1000)
        expect(p.locator('#typing')).to_be_empty(timeout=8000)
        p.context.close()

    there=channels[1]
    p=admin.open(browser,width,errors)
    p.goto(url)
    to_chat(p)
    p.wait_for_timeout(300)
    inside=p.locator(f'#channels [data-channel="{there}"]')
    eva.post("typing",channelId=there)
    expect(inside.locator('.fruit')).to_have_class('fruit v4')
    p.wait_for_timeout(20)
    after_update(p,lambda:eva.act("message",channelId=there,text="Primeira parte"))
    p.wait_for_timeout(20)
    eva.post("typing",channelId=there)
    p.wait_for_timeout(200)
    if width<=860:
        p.click('#menu')
    inside.click()
    expect(p.locator('#messages article').last).to_contain_text('Primeira parte')
    expect(p.locator('#typing')).to_have_text('Eva está escrevendo',timeout=1000)
    eva.act("message",channelId=there,text="Segunda parte")
    expect(p.locator('#messages article').last).to_contain_text('Segunda parte')
    expect(p.locator('#typing')).to_be_empty(timeout=1000)
    p.context.close()
    assert not errors,errors
    print('OK outros canais',width)


def working(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin=crew.admin
    p=admin.open(browser,width,errors)
    p.goto(url)
    to_chat(p)
    rows=p.locator('#messages article')
    phone=width<=860
    brand='.top' if phone else '.projectPicker'

    def signals(on,ms=700):
        expect(p.locator('.receipt .fruit')).to_have_count(on)
        def turning(*places):
            settled(p,lambda found:brand in found["where"] and all((place in found["where"])==bool(on) for place in places),ms)
        if phone:
            turning('.receipt')
            p.click('#menu')
            turning('#team')
            p.click('#menu')
        else:
            turning('.receipt','#team')

    task=admin.act("create",text="Só com a tarefa")
    admin.act("delegate",id=task,version=0,agent="@editor")
    expect(p.locator('.receipt')).to_have_text('@editor: na caixa')
    signals(0)
    consult=lambda:call(url,crew.token,"inbox")
    consult()
    expect(p.locator('.receipt')).to_have_text('@editor consultou')
    signals(1)
    expect(p.locator('.receipt .fruit')).to_have_class('fruit v3')
    assert p.locator('.receipt .fruit').bounding_box()["width"]==16
    crew.submit(task,1,'Pronto.')
    expect(rows.last).to_contain_text('Pronto.')
    expect(p.locator('.receipt')).to_have_text('@editor consultou')
    signals(0)

    admin.act("message",text="@editor confere?")
    asked=admin.send("state")["messages"][-1]["id"]
    consult()
    receipt=p.locator(f'#message-{asked} .receipt')
    expect(receipt).to_have_text('@editor consultou')
    signals(1)
    call(url,crew.token,"send",text="Confere.",replyTo=asked,requestId="confere")
    expect(receipt).to_have_text('@editor respondeu')
    signals(0)

    admin.act("message",text="@editor e o prazo?")
    asked=admin.send("state")["messages"][-1]["id"]
    late=p.locator(f'#message-{asked} .receipt')
    consult()
    expect(late).to_have_text('@editor consultou')
    signals(1)
    fetched=0
    def aged(route):
        answer=route.fetch()
        data=answer.json()
        next(m for m in data["messages"] if m["id"]==asked)["fetched"]["editor"]=fetched
        route.fulfill(response=answer,json=data)
    p.route('**/api/state**',aged)
    fetched=int(time.time()*1000)-597_000
    after_update(p,lambda:admin.act("message",text="Sem pressa"))
    signals(1,300)
    expect(late.locator('.fruit')).to_have_count(0)
    expect(late).to_have_text('@editor consultou')
    signals(0)
    fetched=int(time.time()*1000)-660_000
    p.add_init_script("window.turned=0;new MutationObserver(()=>{window.turned+=document.querySelectorAll('.receipt .fruit').length}).observe(document,{subtree:true,childList:true})")
    p.reload()
    to_chat(p)
    expect(late).to_have_text('@editor consultou')
    signals(0)
    assert p.evaluate("window.turned")==0
    p.context.close()

    p=admin.open(browser,width,errors)
    def sending(route):
        answer=route.fetch()
        data=answer.json()
        last=next(m for m in data["messages"] if m["id"]==asked)
        last.pop("fetched",None)
        last["notices"]=dict(editor=dict(status="sending",at=int(time.time()*1000)-1000))
        route.fulfill(response=answer,json=data)
    p.route('**/api/state**',sending)
    p.goto(url)
    to_chat(p)
    expect(p.locator(f'#message-{asked} .receipt')).to_have_text('@editor: enviando aviso')
    signals(1)
    p.context.close()
    assert not errors,errors
    print('OK trabalhando',width)


def motion(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin=crew.admin
    key=admin.act("create",text="Tarefa na fila")
    crew.deliver('Exportação em CSV','Incluí a marca.')
    p=admin.open(browser,width,errors)
    p.add_init_script(COUNT)
    p.goto(url)
    if width<=860:
        p.click('[role=tab][data-tab=queued]')
    found=stir(p,2500)
    assert 8<found["rate"]<=26 and '.card' not in found["where"],found
    p.click(f'#board [data-open="{key}"]')
    settled(p,lambda found:found["frames"]==0,900)
    p.click('#close')
    assert stir(p)["frames"]>0
    if width==1440:
        seen,both=p.evaluate("""async()=>{
          const scenes=[...document.querySelectorAll('#board h2 svg')],seen=new Set(),both=[]
          const watch=new MutationObserver(list=>{
            const now=new Set(list.map(item=>scenes.indexOf(item.target.closest('svg'))))
            for(const n of now)seen.add(n)
            if(now.size>1)both.push([...now])
          })
          for(const scene of scenes)watch.observe(scene,{subtree:true,attributes:true,attributeFilter:['d','transform']})
          await new Promise(done=>setTimeout(done,11000))
          return [seen.size,both]
        }""")
        assert seen==4 and len(both)<=4 and all(len(pair)==2 for pair in both),(seen,both)
    else:
        found=stir(p,11000)["where"]
        assert '#board h2' in found,found
    p.emulate_media(reduced_motion='reduce')
    p.reload()
    expect(p.locator('#shell')).to_be_visible()
    settled(p,lambda found:found==dict(rate=0,frames=0,where=[]),900)
    to_chat(p)
    p.locator('#send textarea').focus()
    p.evaluate("()=>{window.watching=0;new MutationObserver(list=>window.watching+=list.length).observe(document.querySelector('#send .fruit'),{subtree:true,attributes:true});window.frames_=0}")
    p.keyboard.type('oi, tudo bem?',delay=30)
    crew.member.post("typing",channelId=admin.send("state")["channelId"])
    expect(p.locator('#typing')).to_have_text('Bia está escrevendo')
    p.wait_for_timeout(300)
    assert p.evaluate("()=>[window.frames_,window.watching]")==[0,0]
    p.context.close()

    ctx=browser.new_context(viewport=dict(width=width,height=850))
    p=ctx.new_page()
    p.set_default_timeout(5000)
    p.add_init_script(COUNT)
    p.goto(url)
    expect(p.locator('.door .juice')).to_be_visible()
    found=stir(p)
    assert found["frames"]>0 and '.brand' in found["where"] and 'outro' in found["where"],found
    p.evaluate("()=>{document.querySelector('#landing').hidden=true}")
    settled(p,lambda found:found["frames"]==0)
    p.reload()
    p.fill('#username','Ana')
    p.fill('#password','test-account-only')
    p.click('#enter')
    expect(p.locator('#shell')).to_be_visible()
    expect(p.locator('.juice,.splash,.brand .fruit')).to_have_count(0)
    if width<=860:
        p.click('[role=tab][data-tab=queued]')
    p.click(f'#board [data-open="{key}"]')
    settled(p,lambda found:found["frames"]==0)
    ctx.close()

    p=admin.open(browser,width,errors)
    p.add_init_script(FAST)
    p.goto(url)
    to_chat(p)
    p.wait_for_timeout(300)
    p.evaluate("drawn.length=0")
    found=stir(p,3000)
    gaps=p.evaluate("()=>drawn.slice(1).map((at,n)=>at-drawn[n])")
    assert 8<found["rate"]<=26 and len(gaps)>20 and min(gaps)>=1000/26,(found,min(gaps))
    p.context.close()

    there=admin.post("channels",action="create",name="clientes")["id"]
    p=admin.open(browser,width,errors)
    p.add_init_script(WATCHED)
    p.goto(url)
    to_chat(p)
    brand='.top>.fruit' if width<=860 else '#projectPicker .fruit'
    pose=lambda place:p.locator(place).evaluate("node=>node.innerHTML")
    rest=pose('#chat .head .fruit')
    p.wait_for_function("([place,rest])=>document.querySelector(place).innerHTML!==rest",arg=[brand,rest])
    p.emulate_media(reduced_motion='reduce')
    p.wait_for_timeout(300)
    assert pose(brand)==rest
    here=admin.send("state")["channelId"]
    for n in range(12):
        crew.member.post("typing",channelId=here)
        expect(p.locator('#typing')).to_have_text('Bia está escrevendo')
        crew.member.act("message",text=f"Recado {n}")
        expect(p.locator('#typing')).to_be_empty()
    p.wait_for_timeout(300)
    forgotten="[watched.size>0,[...watched].filter(node=>!node.isConnected).length]"
    assert p.evaluate(forgotten)==[True,0]
    turning=p.locator(f'#channels [data-channel="{there}"] .fruit')
    crew.member.post("typing",channelId=there)
    expect(turning).to_have_count(1)
    p.wait_for_timeout(300)
    expect(turning).to_have_count(0,timeout=8000)
    assert p.evaluate(forgotten)==[True,0]
    p.emulate_media(reduced_motion='no-preference')
    p.wait_for_function("([place,rest])=>document.querySelector(place).innerHTML!==rest",arg=[brand,rest])
    p.context.close()
    assert not errors,errors
    print('OK quadros',width)


def fruits(browser,url,width):
    errors=[]
    crew=Crew(url)
    admin=crew.admin
    phone=width<=860
    p=admin.open(browser,width,errors)
    held=[]
    p.route('**/api/session',lambda route:held.append(route))
    p.goto(url)
    splash=p.locator('.splash .fruit')
    box=splash.bounding_box()
    assert abs(box["x"]+box["width"]/2-width/2)<1 and abs(box["y"]+box["height"]/2-425)<1 and box["width"]==96,box
    assert '.splash' in p.evaluate(STIR,500)["where"]
    held[0].continue_()
    expect(p.locator('#shell')).to_be_visible()
    expect(splash).to_have_count(0)
    p.unroute('**/api/session')

    brand='.top' if phone else '.projectPicker'
    look="node=>['.ink','.pulp','.seed'].map(name=>getComputedStyle(node.querySelector(name)).fill)"
    dark,paper,yellow='rgb(23, 21, 14)','rgb(255, 254, 249)','rgb(255, 209, 46)'
    if phone:
        mark=p.locator('.top>.fruit')
        p.click('[role=tab][data-tab=review]')
        assert mark.evaluate(look)==[dark,paper,dark]
        p.click('#menu')
        assert mark.evaluate(look)==[paper,yellow,dark]
        p.click('#menu')
        p.click('[role=tab][data-tab=queued]')
        assert mark.evaluate(look)==[paper,yellow,dark]
        assert mark.bounding_box()["width"]==26
    else:
        assert p.locator('#projectPicker .fruit').bounding_box()["width"]==28
    assert brand in stir(p)["where"]
    team=p.locator('#team .teamLine svg')
    expect(team.locator('path')).to_have_count(4)
    expect(p.locator('#team svg[aria-label="Pessoa"]')).to_have_count(3)
    expect(p.locator('#team svg.robot[aria-label="Bot"]')).to_have_count(1)
    if phone:
        p.click('#menu')
    assert team.first.bounding_box()["width"]==18
    if phone:
        p.click('#menu')

    to_chat(p)
    field=p.locator('#send textarea')
    expect(field).to_have_attribute('placeholder','Mensagem' if phone else 'Mensagem em #engenharia')
    expect(field).to_have_attribute('aria-label','Mensagem em #engenharia')
    expect(p.locator('#messages .vazia .juice')).to_be_visible()
    assert p.locator('#send .fruit').bounding_box()["width"]==26
    expect(p.locator('#chat .head .fruit')).to_have_count(1)
    settled(p,lambda found:{'#messages',brand}==set(found["where"]))
    pose="()=>document.querySelector('#send .fruit').innerHTML"
    poses=[p.evaluate(pose)]
    for key in 'abc':
        p.keyboard.press(key)
        poses.append(p.evaluate(pose))
    assert len(set(poses))==4
    settled(p,lambda found:brand in found["where"] and '#send' not in found["where"],400)
    if phone:
        p.set_viewport_size(dict(width=1440,height=850))
        expect(field).to_have_attribute('placeholder','Mensagem em #engenharia')
        p.set_viewport_size(dict(width=width,height=850))

    visit(p,'access')
    empty=p.locator('#settings .emptyCard').filter(has_text='Nenhum convite pendente.')
    assert empty.locator('.fruit').bounding_box()["width"]==38
    for view in ('github','agents','access'):
        visit(p,view)
        head=p.locator('#settings .dashHead')
        expect(head.locator('.fruit')).to_have_count(1)
        expect(p.locator('#settings h2 .fruit')).to_have_count(0)
        assert head.locator('.fruit').bounding_box()["width"]==34
        p.mouse.move(2,2)
        settled(p,lambda found:found["where"]==[brand],400)
    head.hover()
    assert '#settings .dashHead' in stir(p)["where"]
    crew.admin.post("invite",role="viewer")
    after_update(p,lambda:Person(url,"Davi",admin.post("invite")["code"]))
    expect(cards(p,'Pessoas')).to_have_count(4)
    head.hover()
    assert '#settings .dashHead' in stir(p)["where"]
    p.mouse.move(2,2)
    settled(p,lambda found:found["where"]==[brand])
    head.dispatch_event('pointerenter',dict(pointerType='touch'))
    settled(p,lambda found:found["where"]==[brand])

    visit(p,'agents')
    held.clear()
    p.route('**/api/agents/check',lambda route:held.append(route))
    p.get_by_role('button',name='Testar conexão com OpenBot').click()
    wait=p.locator('.planners .loading')
    expect(wait).to_have_count(1)
    assert wait.bounding_box()["width"]==24 and '#settings .row' in stir(p)["where"]
    held[0].continue_()
    expect(wait).to_have_count(0)
    p.get_by_role('button',name='Vincular').click()
    expect(p.locator('#botContact .loading')).to_have_count(1)
    settled(p,lambda found:found["where"]==['dialog'])
    call(url,crew.token,"members")
    expect(p.locator('#botContact')).to_contain_text('Identidade consultada')
    expect(p.locator('#botContact .loading')).to_have_count(0)
    p.click('#close')

    p.click('.dock [data-view=board]' if phone else 'aside [data-view=board]')
    if phone:
        p.click('#openSearch')
    p.fill('#search','inexistente')
    expect(p.locator('#board .none').first).to_have_text('Nada com “inexistente”.')
    expect(p.locator('#board .none .fruit')).to_have_count(0)
    p.route('**/api/events**',lambda route:route.abort())
    p.reload()
    expect(p.locator('#connection')).to_have_text('Sem conexão. Tentando de novo.')
    assert '#connection' in stir(p)["where"]
    p.context.close()
    assert not errors,errors
    print('OK maracujás',width)


def evidence(browser,url,width):
    import hmac
    started=time.monotonic()
    errors=[]
    admin=Person(url,"Lia")
    crew=admin.post("bots",action="add",handle="reviewer",board=True,platform="Codex")["token"]
    author=admin.post("bots",action="add",handle="author",board=True,platform="Claude Code")["token"]
    origin=admin.act("create",text="Ajustar login")
    admin.act("delegate",id=origin,agent="@author",version=0)
    call(url,author,"submit",id=origin,version=1,requestId="original",text="Primeira versão")
    instruction="Preserve o código e o foco no login."
    admin.act("revise",id=origin,version=2,text="Observação da tarefa anterior",
              decision=dict(area="Login",rule=instruction,reason="Evitar redigitação"))
    name="seatrunk/piloto"
    repo=admin.post("repos",action="connect",repo=name,token="test-provider")["id"]
    key=admin.post("repos",action="import",id=repo,kind="pulls",number=12)["task"]
    secret=admin.post("repos",action="hook",id=repo,enabled=True)["secret"]
    test="Mantém código e foco após três atualizações"
    def event(**fields):
        raw=json.dumps(dict(fields,repository=dict(full_name=name))).encode()
        req=urllib.request.Request(url+f"/hooks/github/{repo}",raw,{"Content-Type":"application/json",
            "X-Hub-Signature-256":"sha256="+hmac.digest(secret.encode(),raw,"sha256").hex()})
        with urllib.request.urlopen(req,timeout=5) as r:
            assert r.status==204
    def job(sha,run,result):
        event(action="completed",workflow_job=dict(id=run+100,run_id=run,head_sha=sha,name="Chromium",
            workflow_name="Interface",status="completed",steps=[dict(name=test,number=3,status="completed",conclusion=result)]))
    def change(before,sha,n):
        event(action="synchronize",before=before,after=sha,pull_request=dict(number=12,
            updated_at=f"2026-01-01T00:00:0{n}Z",head=dict(sha=sha)))
    a,b,c="a"*40,"b"*64,"c"*64
    job(a,10,"failure")
    change(a,b,1)
    admin.act("edit",id=key,version=0,area="Login",text="Mostrar tempo até expirar")
    admin.act("delegate",id=key,version=1,agent="@reviewer")
    assignment,=call(url,crew,"wakeup")["mentions"]
    assert assignment["task"]==key and assignment["decisions"][0]["rule"]==instruction
    assert "Observação da tarefa anterior" not in json.dumps(assignment,ensure_ascii=False)
    call(url,crew,"submit",id=key,version=2,requestId="s1",text="Ajustado",test=test,sha=b)
    p=admin.open(browser,width,errors)
    p.goto(url)
    if width<=860:
        p.click('[role=tab][data-tab=review]')
    p.locator(f'#board [data-open="{key}"]').first.click()
    panel=p.locator("dialog")
    expect(panel.locator(".runProof")).to_contain_text("Sem etapa confirmada")
    job(b,11,"success")
    expect(panel.locator(".runProof")).to_contain_text("Anterior falhou")
    expect(panel.locator(".runProof")).to_contain_text("Atual passou")
    expect(panel.locator(".runProof code")).to_have_text([a,b])
    expect(panel.locator(".stepProof a")).to_have_count(2)
    assert not p.evaluate(OVERFLOW)
    change(b,c,2)
    expect(panel.locator(".runProof")).to_contain_text("O PR mudou")
    expect(panel.locator(".stepProof a")).to_have_count(0)
    expect(panel.get_by_role("button",name="Aprovar e concluir")).to_have_count(0)
    assert not p.evaluate(OVERFLOW)
    p.context.close()
    assert not errors,errors
    print("OK evidence",width,"seconds",round(time.monotonic()-started,2))


def guide(browser,url,width):
    errors=[]
    ctx=browser.new_context(viewport=dict(width=width,height=850),reduced_motion="reduce")
    p=ctx.new_page()
    p.set_default_timeout(5000)
    p.on("pageerror",lambda e: errors.append(str(e)))
    p.goto(url)
    p.fill("#username","Ana")
    p.fill("#password","test-account-only")
    p.click("#enter")
    g=p.locator("#guide")
    def step(index):
        btn=g.locator("nav button").nth(index)
        btn.click()
        expect(btn).to_have_attribute("aria-current","step")
        assert g.locator("dialog").evaluate("d=>d.scrollWidth===d.clientWidth")
    def click(text):
        g.get_by_role("button",name=text,exact=True).click()
    def state():
        return ctx.request.get(url+"/api/state").json()
    def reopen():
        if width<=860:p.click("#menu")
        p.click("#openProfile")
        p.get_by_role("button",name="Primeiros passos").click()
        expect(g.locator("dialog")).to_be_visible()
    expect(g.locator("h1")).to_contain_text("Seu time")
    assert "#guide" not in p.url
    before=state()
    writes=[]
    p.on("request",lambda r:writes.append(r.method) if r.method!="GET" else None)
    p.keyboard.press("ArrowRight")
    expect(g.locator("h1")).to_contain_text("Escolha o projeto")
    click("Ver agentes")
    box=g.locator("select")
    box.select_option("3")
    expect(g.locator(".sample")).to_contain_text("conferir a lista")
    click("Conexão e permissões")
    expect(g.locator(".sample")).to_contain_text("Cole uma vez")
    p.keyboard.press("Escape")
    expect(g.locator("select")).to_have_value("3")
    click("Ver T3 Code")
    click("Simular conexão")
    assert g.locator("input[readonly]").count()==2
    g.locator("input[type=checkbox]").uncheck()
    click("Simular teste")
    expect(g.locator(".article")).to_contain_text("apenas neste projeto")
    box.select_option("2")
    expect(g.locator(".sample")).to_contain_text("custo")
    click("Ver Malinois")
    click("Ver a missão de exemplo")
    g.locator("summary").click()
    message=json.loads(g.locator("pre").text_content())
    assert message["type"]=="mission.submit" and message["protocolVersion"]=="1.0"
    assert message["payload"]["requestedMode"]=="plan"
    assert "Ana" not in str(message)
    click("Praticar")
    click("Criar tarefa")
    click("Simular entrega")
    expect(g.locator(".sample")).to_contain_text("10 de 12")
    expect(g.get_by_role("button",name="Aprovar e concluir")).to_have_count(0)
    click("Pedir ajuste")
    click("Ver quadro")
    expect(g).to_have_count(0)
    p.reload()
    expect(p.locator("#shell")).to_be_visible()
    expect(g).to_have_count(0)
    reopen()
    expect(g.locator(".sample")).to_contain_text("Faltaram dois")
    click("Simular correção")
    expect(g.locator(".sample")).to_contain_text("12 de 12")
    click("Aprovar e concluir")
    expect(g.locator(".sample")).to_contain_text("Concluído")
    click("Ver o quadro")
    expect(g).to_have_count(0)
    expect(p.locator("#board")).to_be_visible()
    assert not writes,writes
    after=state()
    for key in ["revision","tasks","bots","messages","t3"]:
        assert before.get(key)==after.get(key),key
    reopen()
    expect(g.locator("h1")).to_contain_text("Seu time")
    step(1)
    click("Novo projeto")
    expect(p.locator("#detail-title")).to_have_text("Novo projeto")
    p.click("#close")
    reopen()
    click("Abrir Acessos")
    expect(p.locator("#shell")).to_have_attribute("data-view","access")
    reopen()
    step(2)
    click("Conexão e permissões")
    click("Abrir Agentes")
    expect(p.locator("#shell")).to_have_attribute("data-view","agents")
    reopen()
    step(3)
    click("Abrir Integrações")
    expect(p.locator("#detail-title")).to_have_text("Conectar T3 Code")
    p.click("#close")
    assert not writes,writes
    # Exercise the already connected path with a loopback T3 endpoint.
    assert ctx.request.post(url+"/api/t3",data=dict(action="connect",
        url=f"http://127.0.0.1:{mock.server_port}/t3code/mcp",token=Provider.pairing_code)).ok
    p.reload()
    expect(p.locator("#shell")).to_be_visible()
    reopen()
    expect(g.locator("h1")).to_contain_text("T3 Code está conectado")
    click("Abrir permissões do T3")
    expect(p.locator("#detail-title")).to_have_text("Permissões de bots")
    p.click("#close")
    assert not writes,writes
    for role,proposals in (("viewer",False),("member",False),("member",True)):
        code=ctx.request.post(url+"/api/invite",data=dict(role=role,proposals=proposals)).json()["code"]
        guest=browser.new_page(viewport=dict(width=width,height=850))
        guest.set_default_timeout(5000)
        guest.on("pageerror",lambda e:errors.append(str(e)))
        guest.goto(url+"/#invite="+code)
        guest.fill("#username",role+str(int(proposals)))
        guest.fill("#password","test-guest-only")
        guest.click("#enter")
        tour=guest.locator("#guide")
        expect(tour.locator("h1")).to_contain_text("Seu time")
        tour.locator("nav button").nth(1).click()
        expect(tour.locator(".micro")).to_contain_text("observador" if role=="viewer" else "membro")
        expect(tour.get_by_text("Abrir Acessos")).to_have_count(0)
        tour.locator("nav button").nth(2).click()
        tour.get_by_text("Conexão e permissões").click()
        expect(tour.locator(".desc")).to_contain_text("Solicitar bot" if proposals else "administrador")
        tour.locator("nav button").nth(3).click()
        expect(tour.get_by_text("Abrir Integrações")).to_have_count(0)
        tour.locator("nav button").nth(5).click()
        if role=="viewer":expect(tour.get_by_text("Ver tarefa",exact=True)).to_be_visible()
        guest.keyboard.press("Escape")
        expect(tour).to_have_count(0)
        guest.close()
    ctx.close()
    assert not errors,errors
    print("OK guia",width)


def openbot(browser,url,width):
    errors=[]
    admin=Person(url,"Lia")
    p=admin.open(browser,width,errors)
    ctx=p.context
    ctx.grant_permissions(["clipboard-read","clipboard-write"],origin=url)
    p.goto(url)
    visit(p,"agents")
    def click(name):
        p.get_by_role("button",name=name,exact=True).click()
    click("+ Conectar bot")
    provider(p,"OpenBot")
    assert not p.evaluate(OVERFLOW)
    p.get_by_label("Nome de exibição").fill("Editor")
    click("Criar e copiar configuração")
    status=p.locator("#botContact")
    expect(p.locator("dialog")).to_contain_text("Configuração copiada")
    expect(p.get_by_role("link",name="Abrir OpenBot",exact=True)).to_have_attribute("href","https://openbot.run/app")
    text=p.evaluate("navigator.clipboard.readText()")
    assert text==p.locator("dialog pre.promptBox").text_content()
    for part in ["maracuja-editor",url+"/mcp","OAuth 2.1","maracuja_wakeup","contextLimit=6",
                 "openbot.list_routines","openbot.create_webhook_routine","openbot.update_webhook_routine",
                 "signal.openbot.run","hooks.openbot.run","webhookTicket","mention.created",
                 url+"/hooks/openbot/pair","confirmWebhook","webhookConfirmed","m-editor-ID"]:
        assert part in text,part
    assert "mar_" not in text and "maracuja_register_wake" not in text
    routine=text.split("\n\n")[-1]
    assert "maracuja-editor" in routine and "m-editor-ID" in routine
    assert routine.index("confirmWebhook")<routine.index("pendingCount")
    assert "webhookTicket" not in routine and "openbot.create_webhook_routine" not in routine
    assert "encerre sem responder" not in text
    assert not p.evaluate(OVERFLOW)
    p.get_by_text("Ver configuração",exact=True).click()
    assert not p.evaluate(OVERFLOW)
    assert not admin.send("state")["bots"][0]["pairing"]
    # A real local consent page. Nothing is sent to OpenBot or a public callback.
    uri=url+"/mock-return"
    client=browser.new_context()
    cid=client.request.post(url+"/oauth/register",data=dict(client_name="OpenBot",redirect_uris=[uri])).json()["client_id"]
    verifier="local-only-code-verifier-0123456789-abcdefghijk"
    challenge=base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    auth=dict(client_id=cid,redirect_uri=uri,response_type="code",code_challenge=challenge,
              code_challenge_method="S256",state="from-test",resource=url+"/mcp")
    oauth=ctx.new_page()
    oauth.set_default_timeout(5000)
    oauth.on("pageerror",lambda e:errors.append(str(e)))
    oauth.route(uri+"*",lambda r:r.fulfill(status=200,body="ok"))
    oauth.goto(url+"/oauth/authorize?"+urllib.parse.urlencode(auth))
    expect(oauth.get_by_label("Qual bot autorizar?")).to_have_value("editor")
    expect(oauth.get_by_label("Permitir respostas automáticas pelo OpenBot")).to_be_checked()
    assert not oauth.evaluate(OVERFLOW)
    box=oauth.locator(".oauthCard").bounding_box()
    assert abs(box["x"]+box["width"]/2-width/2)<2
    assert oauth.get_by_label("Qual bot autorizar?").bounding_box()["width"]>=box["width"]-66
    expect(oauth.get_by_role("button",name="Autorizar conexão")).to_be_in_viewport(ratio=1)
    oauth.get_by_role("button",name="Autorizar conexão").click()
    oauth.wait_for_url(uri+"*")
    code=parse_qs(urllib.parse.urlparse(oauth.url).query)["code"][0]
    exchange=client.request.post(url+"/oauth/token",form=dict(grant_type="authorization_code",code=code,
                               redirect_uri=uri,client_id=cid,code_verifier=verifier,resource=url+"/mcp"))
    token=exchange.json()["access_token"]
    client.close()
    oauth.close()
    assert call(url,token,"wakeup",contextLimit=6)["pendingCount"]==0
    ticket=call(url,token,"members")["webhookTicket"]
    expect(status).to_contain_text("Aguardando o pareamento")
    assert ticket not in text and token not in text
    req=urllib.request.Request(url+"/hooks/openbot/pair",json.dumps(dict(url=mock.hook,key="whsec_"+"A"*43+"=")).encode(),
                               {"Authorization":"Bearer "+ticket,"Content-Type":"application/json"})
    with urllib.request.urlopen(req,timeout=5) as response:
        assert json.load(response)["waitingForMcp"]
    expect(status).to_contain_text("aguardando confirmação pelo MCP")
    name,packet=mock.calls[-1]
    assert name=="webhook"
    assert call(url,token,"members",confirmWebhook=packet["body"]["data"]["challenge"])["webhookConfirmed"]
    expect(status).to_contain_text("Teste confirmado por @editor")
    expect(p.get_by_text("Mencione @editor no canal para conferir a resposta no fio.")).to_be_visible()
    expect(p.get_by_text("Configuração copiada.",exact=False)).not_to_be_visible()
    assert not p.evaluate(OVERFLOW)
    click("Concluir")
    # Existing OAuth login without a route: one copy opens the signed window again.
    admin.post("bots/openbot",action="disable",handle="editor")
    click("Gerenciar")
    click("Parear e copiar")
    expect(status).to_contain_text("Aguardando o pareamento")
    assert call(url,token,"members")["webhookTicket"]!=ticket
    assert p.evaluate("navigator.clipboard.readText()")==text
    # If the browser refuses clipboard access, expose the same text without reissuing a ticket.
    active=call(url,token,"members")["webhookTicket"]
    p.evaluate("Object.defineProperty(navigator,'clipboard',{value:undefined,configurable:true})")
    click("Copiar novamente")
    expect(p.locator("dialog")).to_contain_text("O navegador bloqueou a cópia")
    expect(p.locator("dialog pre.promptBox")).to_be_visible()
    assert p.evaluate("getSelection().toString()")==text
    assert call(url,token,"members")["webhookTicket"]==active
    assert not p.evaluate(OVERFLOW)
    assert not errors,errors
    ctx.close()
    print("OK openbot",width)


def requests(browser,url,width):
    errors=[]
    admin=Person(url,"Lia")
    key=admin.post("bots",action="add",handle="writer",board=True,platform="Claude Code")["token"]
    admin.act("message",text="Apenas pedidos filtrados. Excluir telefones.")
    admin.act("message",text="Comentário sem relação",replyTo=1)
    admin.act("message",text="Gerar o CSV.",replyTo=2)
    task=admin.act("create",source=3)
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel=p.locator("dialog")
    def show(tid,stage):
        if width<=860:
            p.click(f'[role=tab][data-tab={stage}]')
        p.locator(f'#board [data-open="{tid}"]').first.click()
        expect(p.locator('#ref')).to_have_text(tid)
    def click(text):
        panel.get_by_role('button',name=text,exact=True).click()
    show(task,"queued")
    picks=panel.get_by_role("checkbox")
    expect(picks).to_have_count(2)
    expect(picks.first).not_to_be_checked()
    picks.first.check()
    assert not p.evaluate(OVERFLOW)
    with p.expect_request(lambda r:r.url.endswith('/api/commands')) as req:
        click("Pedir plano ao OpenBot")
    assert req.value.post_data_json["context"]==[1]
    expect(panel).to_contain_text("Pedido do plano")
    p.click("#close")
    tid=admin.act("create",text="Exportar CSV")
    admin.act("delegate",id=tid,agent="@writer",version=0)
    call(url,key,"submit",id=tid,version=1,text="Entreguei o CSV.",requestId="draft",
         checks=[dict(criterion="Filtro",evidence="Duas de três linhas"),dict(criterion="Excluir telefones")])
    show(tid,'review')
    expect(panel).to_contain_text("Excluir telefones · Sem prova")
    expect(panel.locator('[data-act=approve]')).to_be_visible()
    admin.act("edit",id=tid,version=2,text="Exportar PDF")
    expect(panel.locator("#decide")).to_contain_text("Proposta desatualizada")
    expect(panel.locator('[data-act=approve]')).to_have_count(0)
    expect(panel.locator("details[open]")).to_contain_text("Exportar CSV")
    expect(panel.locator("#detail-title")).to_have_text("Exportar PDF")
    assert not p.evaluate(OVERFLOW)
    p.reload()
    show(tid,'review')
    expect(panel.locator('[data-act=approve]')).to_have_count(0)
    click('Pedir ajuste')
    panel.get_by_label("Ajuste para "+tid).fill("Trocar o formato")
    click("Enviar ajuste")
    expect(panel).to_contain_text("Trocar o formato")
    p.click("#close")
    admin.post("t3",action="connect",url=f"http://127.0.0.1:{mock.server_port}/t3code/mcp",token=Provider.pairing_code)
    admin.post("t3",action="grant",handle="writer",enabled=True,direct=False)
    tid=admin.act("create",text="Baixar CSV")
    proposal=call(url,key,"t3_dispatch",taskId=tid,project="maracujá",prompt="Baixar CSV",requestId="t3-1")
    admin.act("edit",id=tid,version=0,text="Baixar PDF")
    expect(p.locator("#gitCount")).to_have_text("1")
    show(tid,"queued")
    click("Ver execução")
    expect(panel).to_contain_text("Baixar CSV")
    expect(panel).to_contain_text("Baixar PDF")
    expect(panel.get_by_role("button",name="Aprovar e rodar")).to_have_count(0)
    assert not p.evaluate(OVERFLOW)
    click("Reformular")
    expect(panel.get_by_label("Instrução para o T3 Code")).to_have_value(tid+": Baixar PDF")
    click("Iniciar no T3 Code")
    expect(panel).not_to_be_visible()
    expect(p.locator("#gitCount")).to_be_hidden()
    assert [r["status"] for r in admin.send("state")["t3"]["runs"]]==["running","superseded"]
    assert admin.task(tid)["status"]=="working"
    assert not p.evaluate(OVERFLOW)
    p.context.close()
    # A missing receipt is recoverable from a different account. Neither a
    # member nor an observer should get a second launch button for this work.
    member=Person(url,"Bia",admin.post("invite",role="member",proposals=True)["code"])
    viewer=Person(url,"Caio",admin.post("invite",role="viewer")["code"])
    tid=admin.act("create",text="Conferir os pedidos filtrados")
    calls=lambda:sum(k=="t3code:t3_create_threads" for k,_ in mock.calls)
    before=calls()
    p=admin.open(browser,width,errors)
    panel=p.locator("dialog")
    p.goto(url)
    show(tid,"queued")
    click("Rodar no T3 Code")
    mock.lose_receipt=True
    try:
        click("Iniciar no T3 Code")
        expect(panel).to_contain_text("Confirmação pendente")
    finally:
        mock.lose_receipt=False
    p.click("#close")
    expect(p.locator("#gitCount")).to_have_text("1")
    p.context.close()
    for person in (member,viewer):
        p=person.open(browser,width,errors)
        panel=p.locator("dialog")
        p.goto(url)
        show(tid,"queued")
        expect(panel).to_contain_text("Confirmação pendente")
        expect(panel.get_by_role("button",name="Rodar no T3 Code")).to_have_count(0)
        click("Ver execução")
        expect(panel).to_contain_text("Conferir os pedidos filtrados")
        expect(panel).to_contain_text("A confirmação se perdeu")
        expect(panel.get_by_role("button",name="Encerrar pendência")).to_have_count(0)
        assert not p.evaluate(OVERFLOW)
        p.context.close()
    assert calls()==before+1
    assert not errors,errors
    print("requests OK",width)


def collective(browser,url,width):
    errors=[]
    admin=Person(url,"Lia")
    a=admin.post("bots",action="add",handle="writer",board=True,platform="Claude Code")["token"]
    b=admin.post("bots",action="add",handle="reviewer",board=True,platform="Codex")["token"]
    key=admin.act("create",text="Ajustar login")
    admin.act("delegate",id=key,version=0,agent="@writer")
    call(url,a,"submit",id=key,version=1,requestId="draft",text="Primeira versão")
    p=admin.open(browser,width,errors)
    p.goto(url)
    panel=p.locator("dialog")
    def show(task,status):
        if panel.is_visible():
            p.click('#close')
        if width<=860:
            p.click(f'[role=tab][data-tab={status}]')
        p.locator(f'#board [data-open="{task}"]').first.click()
        expect(p.locator('#ref')).to_have_text(task)
    def click(label):
        panel.get_by_role('button',name=label,exact=True).click()
    show(key,"review")
    click("Pedir ajuste")
    panel.get_by_label("Ajuste para "+key).fill("O formulário perdeu o foco")
    panel.get_by_label("Guardar como decisão").check()
    panel.get_by_label("Área da tarefa").fill("Login")
    panel.get_by_label("Regra",exact=True).fill("Mantenha o valor e o foco do código.")
    panel.get_by_label("Motivo",exact=True).fill("Evitar redigitação.")
    assert not p.evaluate(OVERFLOW)
    click("Enviar ajuste")
    expect(panel.locator(".decisionRow")).to_contain_text("Evitar redigitação.")
    p.click("#close")
    if width<=860:
        p.click('[role=tab][data-tab=queued]')
    p.locator("#new textarea").fill("Exibir tempo restante")
    p.locator("#new").get_by_label("Área da tarefa").fill("Login")
    p.locator("#new").get_by_role("button",name="Criar").click()
    show("MAR-2","queued")
    expect(panel.locator(".decisionRow")).to_contain_text("Mantenha o valor")
    p.wait_for_timeout(650)
    panel.get_by_role("button",name="Passar para @reviewer").click()
    expect(panel.locator('#decide')).to_contain_text("Com @reviewer")
    msg,=call(url,b,"wakeup")["mentions"]
    assert msg["decisions"][0]["rule"]=="Mantenha o valor e o foco do código."
    assert "O formulário perdeu o foco" not in str(msg)
    controls=admin.open(browser,width,errors)
    controls.goto(url)
    visit(controls,'access')
    def share(label,action):
        controls.get_by_role('button',name=label,exact=True).click()
        expect(controls.locator('dialog')).to_contain_text('A equipe mantém o histórico')
        assert not controls.evaluate(OVERFLOW)
        controls.locator('dialog').get_by_role('button',name=action).click()
        expect(controls.locator('dialog')).not_to_be_visible()
    share("Decisões do projeto","Pausar envio")
    expect(panel).to_contain_text("Envio aos agentes pausado neste projeto.")
    assert call(url,b,"wakeup")["mentions"][0]["decisions"]==[]
    share("Decisões pausadas","Retomar envio")
    expect(panel).not_to_contain_text("Envio aos agentes pausado neste projeto.")
    assert call(url,b,"wakeup")["mentions"][0]["decisions"]==msg["decisions"]
    controls.context.close()
    call(url,b,"submit",id="MAR-2",version=1,requestId="draft",text="Tempo visível",model="example/model",costUsd=0.0125)
    expect(panel.locator("#decide")).to_contain_text("Aguardando decisão")
    assert not p.evaluate(OVERFLOW)
    click("Ver origem")
    expect(p.locator('#ref')).to_have_text(key)
    click("Substituir")
    panel.get_by_label("Regra",exact=True).fill("Preservar também a seleção")
    click("Salvar versão")
    expect(panel.locator(".decisionRow")).to_contain_text("v2")
    p.once("dialog",lambda d:d.accept())
    click("Revogar")
    expect(panel.locator(".decisionRow")).to_contain_text("Revogada")
    assert not p.evaluate(OVERFLOW)
    p.click("#close")
    visit(p,"access")
    p.get_by_role("button",name="Decisões do projeto",exact=True).click()
    click("Ver tentativas do projeto")
    expect(panel.locator(".attemptHistory .row")).to_have_count(2)
    latest=panel.locator(".attemptHistory .row").first
    expect(latest).to_contain_text("MAR-2")
    expect(latest).to_contain_text("USD 0,0125")
    expect(latest).to_contain_text("example/model")
    expect(panel).to_contain_text("Custo desconhecido")
    assert not p.evaluate(OVERFLOW)
    click("Voltar")
    click("Cancelar")
    visit(p,"agents")
    p.locator(".uCard").filter(has_text="@reviewer").get_by_role("button",name="Gerenciar").click()
    expect(panel.get_by_label("Instalar e iniciar o acionador")).to_have_value(f"maracuja watch install {url} reviewer codex")
    click("Gerar código de conexão")
    expect(panel.get_by_label("Código de uso único · 5 minutos")).to_have_value(re.compile("^[a-f0-9]{64}$"))
    assert not p.evaluate(OVERFLOW)
    p.context.close()
    assert not errors,errors
    print("OK collective",width)


def chinese(browser,url,width):
    errors=[]
    ctx=browser.new_context(viewport=dict(width=width,height=850),reduced_motion="reduce")
    p=ctx.new_page()
    p.set_default_timeout(3900)
    p.on("pageerror",lambda e: errors.append(str(e)))
    def check(label):
        p.evaluate("document.fonts.ready")
        p.evaluate("()=>new Promise(requestAnimationFrame)")
        assert not errors,errors
        assert not p.evaluate(OVERFLOW),(label,p.evaluate(OVERFLOW))
    p.goto(url)
    p.fill('#username','Lin')
    for lang in ['zh','pt','en','zh']:
        p.click(f'#login [data-lang="{lang}"]')
        expect(p.locator(f'[data-lang="{lang}"]')).to_have_attribute('aria-pressed','true')
        expect(p.locator('#username')).to_have_value('Lin')
    expect(p.locator('html')).to_have_attribute('lang','zh-CN')
    check('login')
    p.fill('#password','test-account-only')
    p.click('#enter')
    guide=p.locator('#guide')
    expect(guide.locator('h1')).to_be_visible()
    for i in range(6):
        guide.locator('nav button').nth(i).click()
        expect(guide.locator('h1')).to_have_text(re.compile('[一-鿿]'))
        assert guide.locator('dialog').evaluate('d=>d.scrollWidth===d.clientWidth')
    p.reload()
    p.wait_for_selector('#shell')
    expect(p.locator('html')).to_have_attribute('lang','zh-CN')
    for action in ['create','message']:
        result=ctx.request.post(url+'/api/commands',data=dict(action=action,text='Aprovar'))
        assert result.ok,result.text()
    p.reload()
    # A user-authored title matching a button label must stay verbatim.
    expect(p.locator('.cardTitle').first).to_contain_text('Aprovar')
    check('board')
    visit(p,'chat')
    expect(p.locator('#messages')).to_contain_text('Aprovar')
    p.locator('#send textarea').fill('请确认')
    check('chat')
    if width<=860:p.click('#menu')
    for lang in ['pt','en','zh']:
        p.click(f'aside [data-lang="{lang}"]')
        expect(p.locator(f'aside [data-lang="{lang}"]')).to_have_attribute('aria-pressed','true')
        expect(p.locator('#send textarea')).to_have_value('请确认')
        expect(p.locator('#messages')).to_contain_text('Aprovar')
    p.click('aside [data-view=agents]')
    check('agents')
    for name in ['DeepSeek','Qwen','自定义']:
        p.get_by_role('button',name='+ 连接机器人',exact=True).click()
        if name=='DeepSeek':check('providers')
        provider(p,name)
        d=p.locator('dialog[open]')
        expect(d.locator('textarea').first).to_have_value(re.compile('[一-鿿]'))
        if name!='DeepSeek':
            expect(d.locator('input[type=url]')).to_be_visible()
        if name=='自定义':
            d.locator('details select').first.select_option('anthropic')
            expect(d.locator('input[type=url]')).to_have_value(re.compile('/v1/messages$'))
        check('custom' if name=='自定义' else name.lower())
        p.keyboard.press('Escape')
        expect(d).to_have_count(0)
    if width in (390,1440):
        # Save and test an alternate model with a local provider fixture.
        p.get_by_role('button',name='+ 连接机器人',exact=True).click()
        provider(p,'Qwen')
        d=p.locator('dialog[open]')
        d.locator('input[maxlength="64"]').first.fill('Lin Q')
        d.locator('input[maxlength="24"]').fill('lin-q')
        d.locator('input[type=url]').fill(f'http://127.0.0.1:{mock.server_port}/custom/v1')
        d.locator('input[type=password]').fill('test-provider')
        d.get_by_label('模型',exact=True).fill('qwen-flash')
        d.get_by_role('button',name='创建机器人',exact=True).click()
        expect(d).to_have_count(0)
        card=p.locator('.uCard').filter(has_text='@lin-q')
        card.get_by_role('button',name='管理',exact=True).click()
        check('manage')
        d.locator('section').filter(has_text='模型 API').get_by_role('button',name='配置',exact=True).click()
        expect(d.get_by_label('模型',exact=True)).to_have_value('qwen-flash')
        expect(d.locator('input[type=password]')).to_have_value('')
        d.get_by_role('button',name='测试连接',exact=True).click()
        expect(d.locator('[role=status]')).to_contain_text('已连接')
        check('edit-model')
        p.keyboard.press('Escape')
        expect(d).to_have_count(0)
    for view in ['access','github']:
        visit(p,view)
        check(view)
    ctx.close()
    assert not errors,errors
    print('OK chinese',width)


def native(browser,url,width):
    errors=[]
    admin=Person(url,"Lia")
    p=admin.open(browser,width,errors)
    p.goto(url)
    if width<=860:
        p.click('#menu')
    p.click('aside [data-view=agents]')
    button=lambda title:p.get_by_role('button',name=title,exact=True)
    button('+ Conectar bot').click()
    panel=p.locator('dialog')
    expect(panel.get_by_text('Gemini CLI',exact=True)).to_have_count(0)
    expect(panel.get_by_text('Gemini',exact=True)).to_be_visible()
    panel.get_by_text('Claude Code',exact=True).click()
    expect(p.get_by_role('radio',name=re.compile('Entrar pelo servidor'))).to_be_checked()
    p.get_by_role('radio',name=re.compile('Configurar manualmente')).check()
    expect(button('Gerar configuração')).to_be_visible()
    p.get_by_role('radio',name=re.compile('Entrar pelo servidor')).check()
    p.get_by_label('Nome de exibição').fill('Revisora')
    expect(p.get_by_label('Identificador, usado nas menções')).to_have_value('revisora')
    button('Criar e entrar').click()
    driver=panel.get_by_label('CLI oficial no servidor')
    expect(driver).to_be_visible()
    expect(driver).to_have_value('claude')
    expect(driver).to_be_disabled()
    expect(driver.locator('option[value=gemini]')).to_have_count(0)
    expect(panel.get_by_role('link',name='Abrir página oficial de login')).to_have_attribute('href','https://claude.ai/test')
    code=panel.get_by_label('Código exibido após autorizar')
    def check_code():
        assert code.input_value()=='teste' and code.evaluate("e=>document.activeElement===e")
    code.fill('teste')
    for _ in range(3):
        with p.expect_response(lambda r:r.url.endswith('/api/bots/runtime/auth') and '"poll"' in (r.request.post_data or '')):
            pass
        p.wait_for_function("() => new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))")
        check_code()
    expect(panel).to_contain_text("Tempo restante para entrar")
    p.click('#close')
    p.reload()
    if width<=860:
        p.click('#menu')
    p.click('aside [data-view=agents]')
    button("Continuar login").click()
    expect(panel.get_by_role('link',name='Abrir página oficial de login')).to_have_attribute('href','https://claude.ai/test')
    expect(code).to_have_value('')
    expect(driver).to_be_disabled()
    button('Cancelar login').click()
    expect(driver).to_be_enabled()
    driver.select_option('cursor')
    expect(button('Entrar com Cursor CLI (agent)')).to_be_disabled()
    driver.select_option('claude')
    button('Entrar com Claude Code CLI').click()
    code.fill('teste')
    button('Enviar código').click()
    expect(panel).to_contain_text('claude · conectado')
    saved=admin.send('state')['bots']
    assert len(saved)==1 and saved[0]['cliRuntime']['signedIn']
    assert not p.evaluate(OVERFLOW)
    p.click('#close')
    button('+ Conectar bot').click()
    panel.get_by_text('Cursor',exact=True).click()
    expect(button('Gerar configuração')).to_be_visible()
    expect(panel.get_by_role('radio',name=re.compile('Entrar pelo servidor'))).to_have_count(0)
    p.click('#close')
    button('+ Conectar bot').click()
    panel.get_by_text('OpenCode',exact=True).click()
    model='opencode/deepseek-v4.1-flash'
    expect(panel.get_by_label('Modelo',exact=True)).to_have_value(model)
    expect(panel.get_by_label('Esforço (effort)')).to_have_value('high')
    p.get_by_role('radio',name=re.compile('Configurar manualmente')).check()
    p.get_by_label('Nome de exibição').fill('Exemplo')
    button('Gerar configuração').click()
    expect(panel.get_by_text('Conectar @exemplo',exact=True)).to_be_visible()
    commands=panel.locator('pre').all_text_contents()
    assert any('opencode run --agent maracuja-exemplo --model '+model+'#high ' in s for s in commands)
    assert any('opencode run --agent maracuja-exemplo --model '+model+' --variant high ' in s for s in commands)
    assert any('opencode mcp add maracuja-exemplo' in s and '--global' not in s for s in commands)
    assert not p.evaluate(OVERFLOW)
    button('Concluir').click()
    button('+ Conectar bot').click()
    panel.get_by_text('OpenCode',exact=True).click()
    expect(p.get_by_role('radio',name=re.compile('Entrar pelo servidor'))).to_be_checked()
    p.get_by_label('Nome de exibição').fill('Nativo')
    button('Criar e entrar').click()
    key=panel.get_by_label('Chave de API do OpenCode')
    if width==390:
        expect(panel.get_by_role('link',name='Abrir painel do OpenCode')).to_have_attribute('href','https://opencode.ai/auth')
        expect(key).to_have_attribute('type','password')
        expect(key).to_have_attribute('autocomplete','off')
        key.fill('fixture')
        with p.expect_response(lambda r:r.url.endswith('/api/bots/runtime/auth') and '"poll"' in (r.request.post_data or '')):
            pass
        expect(key).to_have_value('fixture')
        expect(key).to_be_focused()
        assert not p.evaluate(OVERFLOW)
        p.click('#close')
        p.reload()
        visit(p,'agents')
        button('Continuar login').click()
        expect(key).to_have_value('')
        key.fill('fixture')
        button('Conectar OpenCode').click()
        expect(panel).to_contain_text('opencode · conectado')
        assert 'fixture' not in str(admin.send('state'))
    else:
        expect(panel.get_by_role('link',name='Abrir página oficial de login')).to_have_attribute('href','https://opencode.ai/device')
        expect(panel.get_by_label('Código do dispositivo')).to_have_value('TEST-1234')
        expect(key).to_have_count(0)
        expect(code).to_have_count(0)
        assert not p.evaluate(OVERFLOW)
        button('Cancelar login').click()
        expect(driver).to_be_enabled()
    p.click('#close')
    admin.post('t3',action='connect',name='T3 Code',url=f'http://127.0.0.1:{mock.server_port}/t3code/mcp',token=Provider.pairing_code)
    p.reload()
    if width<=860:
        p.click('#menu')
    p.click('aside [data-view=agents]')
    button('+ Conectar bot').click()
    panel.get_by_text('Claude Code',exact=True).click()
    expect(panel.get_by_role('radio',name=re.compile('Usar o T3 Code'))).to_be_checked()
    expect(button('Conectar pelo T3 Code')).to_be_visible()
    expect(panel.get_by_role('radio',name=re.compile('Entrar pelo servidor'))).not_to_be_checked()
    if width==820:
        p.evaluate("localStorage.setItem('maracuja_lang','en')")
        p.reload()
        p.click('#menu')
        p.click('aside [data-view=agents]')
        button('+ Connect bot').click()
        panel.get_by_text('Claude Code',exact=True).click()
        expect(button('Connect through T3 Code')).to_be_visible()
        panel.get_by_role('radio',name=re.compile('Sign in on the server')).check()
        expect(button('Create and sign in')).to_be_visible()
        assert not p.evaluate(OVERFLOW)
    assert not errors,errors
    p.context.close()
    print('OK native',width)


@contextmanager
def server(width,empty,fake_cli=False):
    with tempfile.TemporaryDirectory() as d:
        env=dict(os.environ, PORT="0", MARACUJA_DATA=d, MARACUJA_EMPTY=empty,
                 GITHUB_MCP_URL=f"http://127.0.0.1:{mock.server_port}/mcp",
                 OPENBOT_TEST_WEBHOOK=mock.hook,OPENBOT_MCP_URL=f"http://127.0.0.1:{mock.server_port}/v1/mcp/team",
                 OPENBOT_MCP_KEY="test-provider",OPENBOT_MCP_AGENT_ID="agent-editor",GROK_OPENBOT_AGENT_ID="agent-grok")
        if fake_cli:
            cli=Path(d,'claude')
            cli.write_text('#!/bin/sh\n[ "$*" = "auth login" ] || exit 1\necho https://claude.ai/test\nread -r code\n[ "$code" = "teste" ]\n')
            cli.chmod(0o700)
            env.update(PATH=d,HOME=d,MARACUJA_CLAUDE_BIN=str(cli))
            opencode=Path(d,'opencode')
            opencode.write_text(f"""#!{sys.executable}
import sys, time
args = sys.argv[1:]
if args == ["--version"]:
    print("1.19.6" if {width} == 390 else "2.6.7")
elif {width} == 390:
    assert args == ["auth", "login", "--provider", "opencode"]
    print("Create an API key at https://opencode.ai/auth", flush=True)
    assert sys.stdin.buffer.read(8) == b"fixture\\r"
else:
    assert args == ["auth", "login", "opencode", "--method", "device"]
    print("Go to https://opencode.ai/device", flush=True)
    print("│   TEST-1234", flush=True)
    time.sleep(20)
""")
            opencode.chmod(0o700)
            env["MARACUJA_OPENCODE_BIN"]=str(opencode)
            env.pop("MARACUJA_CURSOR_BIN",None)
        if width!=820:
            Path(d,"resend.key").write_text("test-provider")
            env.update(CREDENTIALS_DIRECTORY=d,MARACUJA_MAIL_FROM="team@example.org",
                MARACUJA_TEST_MAIL_URL=f"http://127.0.0.1:{mock.server_port}/emails")
        process=subprocess.Popen([str(Path("target/release/maracuja"))],env=env,text=True,stdout=subprocess.PIPE)
        try:
            yield process.stdout.readline().strip().split()[-1]
        finally:
            process.terminate()
            process.wait()


scenes={scene.__name__:scene for scene in (chinese,guide,openbot,requests,evidence,collective,native,strips,lanes,holders,window,sheet,decision,mentions,squads,chat_parts,talk,replies,tones,typing,elsewhere,working,motion,fruits,pages,details,github,entrance,run)}
widths=[int(arg) for arg in sys.argv[1:] if arg.isdigit()] or [1440,820,390]
chosen=[scenes[arg] for arg in sys.argv[1:] if not arg.isdigit()] or list(scenes.values())
with http.server.ThreadingHTTPServer(("127.0.0.1",0),Provider) as mock, sync_playwright() as pw:
    mock.url=f"http://127.0.0.1:{mock.server_port}/v1/mcp/team"
    mock.hook=f"http://127.0.0.1:{mock.server_port}/v1/webhooks/agent"
    mock.calls=[]
    mock.outcome='completed'
    threading.Thread(target=mock.serve_forever,daemon=True).start()
    browser=pw.chromium.launch(executable_path=os.environ.get("CHROME"),args=['--disable-gpu'])
    for scene in chosen:
        mock.calls.clear()
        for width in widths:
            with server(width,"0" if scene is run else "1",fake_cli=scene is native) as url:
                scene(browser,url,width)
    browser.close()
    mock.shutdown()
    if run in chosen:
        assert len([1 for name,_ in mock.calls if name=="send_chat_message"])==len(widths)
        assert all(name in {"list_agents","start_task","wait_for_task","send_chat_message","webhook"} for name,_ in mock.calls)
        starts=[args for name,args in mock.calls if name=="start_task"]
        assert len(starts)==2*len(widths) and all("Rever caso 403" in args["text"] for args in starts[1::2])
