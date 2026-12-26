const $ = s => document.querySelector(s)
const all = s => [...document.querySelectorAll(s)]
const el = (tag, text='', cls='') => Object.assign(document.createElement(tag),{textContent:text,className:cls})
const svg = (tag, attrs, parent) => {
  const node = document.createElementNS('http://www.w3.org/2000/svg',tag)
  for (const [k,v] of Object.entries(attrs)) node.setAttribute(k,v)
  parent?.append(node)
  return node
}
function icon(name) {
  const node = svg('svg', {class:'icon','aria-hidden':'true'})
  svg('use',{href:'#i-'+name},node)
  return node
}
for (const i of all('i[data-icon]')) i.replaceWith(icon(i.dataset.icon))
for(let i=0;i<8;i++) svg('ellipse',{cx:20,cy:10,rx:2.4,ry:4.1,transform:'rotate('+45*i+' 20 20)'},$('#seeds'))
svg('circle',{cx:20,cy:20,r:3},$('#seeds'))
for(let i=0;i<42;i++) svg('path',{d:'M-15 '+(i*5-46)+' C120 '+(200-i*4)+' 170 '+(-145+i*7)+' 398 '+(2+i*4)},$('#waves'))
for(let i=0;i<74;i++) {
  svg('ellipse',{cx:0,cy:-103,rx:58+14*Math.cos(i*.51),ry:155+23*Math.sin(i*.51),transform:'rotate('+i*360/74+')',stroke:i%2?'#ffe07d':'#fff3bd',fill:'none','stroke-width':1.4},$('#bloom'))
}
svg('use',{href:'#fruit',x:-75,y:-75,width:150,height:150},$('#bloom'))

const dialog=$('dialog')
const statuses={queued:'A fazer',working:'Em andamento',review:'Em revisão',done:'Concluído'}
const labels={delegate:'Delegou para',create:'Criou a tarefa',start:'Iniciou uma tentativa',take:'Assumiu a tarefa',return:'Devolveu à fila',submit:'Enviou uma proposta',complete:'Concluiu a tarefa',approve:'Aprovou o plano',revise:'Pediu ajustes',failed:'Falha na execução'}
const tags=['Design','Engenharia','Produto','Pesquisa']
const clock=new Intl.DateTimeFormat('pt-BR',{hour:'2-digit',minute:'2-digit'})
let state,view='board',selected,events,first,setup=false,joining=false,submitting=false,toastTimer
function button(title,action,cls='') {
  const b=el('button',title,cls)
  b.type='button'
  b.onclick=action
  return b
}
function avatar(name,bot=false){
  const node=el('span',bot?'':name.slice(0,2).toUpperCase(),'avatar'+(bot?' robot':''))
  if(bot)node.append(icon('sparkles'))
  return node
}
function showError(message){
  if(dialog.open) $('#problem').textContent=message
  else {
    $('#toast').hidden=false
    $('#toast').textContent=message
    clearTimeout(toastTimer)
    toastTimer=setTimeout(()=>$('#toast').hidden=true,5000)
  }
}
async function api(route,body,method=body?'POST':'GET'){
  const res=await fetch('/api/'+route,{method,headers:{'Content-Type':'application/json'},body:body?JSON.stringify(body):undefined})
  if(res.status===401 && route!=='session'){location.reload();throw Error('Sessão expirada')}
  if(!res.ok)throw Error((await res.json().catch(()=>null))?.error || 'Não foi possível concluir a ação.')
  return res.headers.get('Content-Type')?.includes('application/json')?res.json():null
}
function loginForm(){
  $('#landing').hidden=false
  $('#welcome').textContent=first?'Crie seu espaço':joining?'Entre na equipe':'Que bom te ver'
  $('#hint').textContent=first?'A primeira conta administra a equipe e as integrações.':joining?'Use o código que recebeu do administrador.':'Entre para continuar no Maracujá.'
  $('#enter').textContent=first?'Criar conta e entrar':joining?'Aceitar convite':'Entrar'
  $('#join').hidden=first
  $('#join').textContent=joining?'Já tenho uma conta':'Tenho um convite'
  $('#invitation').hidden=!(setup||joining)
  $('#code').required=setup||joining
  if(setup){
    $('#hint').textContent='Use o código de ativação gerado na VPS para criar a conta administradora.'
    $('#invitation').firstChild.textContent='Código de ativação'
    $('#code').type='password'
    $('#code').autocomplete='one-time-code'
  }
  $('#password').autocomplete=first||joining?'new-password':'current-password'
  $('#login-error').textContent=''
}
$('#join').onclick=()=>{joining=!joining;loginForm()}
$('#login').onsubmit=async e=>{
  e.preventDefault()
  $('#enter').disabled=true
  try{
    await api('session',{name:$('#username').value,password:$('#password').value,invite:(joining||setup)?$('#code').value:null})
    location.reload()
  }catch(error){$('#login-error').textContent=error.message}
  finally{$('#enter').disabled=false}
}
$('#exit').onclick=async()=>{try{await api('session',null,'DELETE');location.reload()}catch(e){showError(e.message)}}
$('#invite').onclick=async()=>{
  $('#shell').classList.remove('expanded')
  try{
    const {code}=await api('invite',{})
    modal('Equipe','Convite de uso único')
    const value=el('input')
    value.readOnly=true
    value.value=code
    value.onclick=()=>value.select()
    $('#detail').append(el('p','Compartilhe este código em privado. Ele expira em 30 minutos e permite entrar no espaço compartilhado.'),value,button('Copiar código',async e=>{
      try{await navigator.clipboard.writeText(code);e.target.textContent='Copiado'}catch{value.select()}
    },'primary'))
  }catch(e){showError(e.message)}
}
function modal(ref,title){
  selected=null
  $('#ref').textContent=ref
  $('#detail-title').textContent=title
  $('#detail').replaceChildren()
  $('#problem').textContent=''
  if(!dialog.open)dialog.showModal()
}
$('#close').onclick=()=>dialog.close()
dialog.onclose=()=>{selected=null;$('#detail').replaceChildren()}
async function refresh(){
  const data=await api('state')
  if(state && data.revision<state.revision)return
  if(state && state.name!==data.name)return location.reload()
  if(state && state.revision===data.revision && state.members===data.members &&
      state.github===data.github && JSON.stringify(state.transports)===JSON.stringify(data.transports) && state.agents.join()===data.agents.join())return
  const old=state?.tasks.find(t=>t.id===selected)
  const prior=state?.messages.at(-1)?.id
  state=data
  $('#who').textContent=state.name
  $('#role').textContent=state.admin?'Administrador':'Membro'
  $('#invite').hidden=!state.admin
  $('#initial').replaceChildren(avatar(state.name))
  $('#count').textContent=state.tasks.filter(t=>t.status==='review').length
  $('#team').replaceChildren(...state.bots.map(bot=>{
    const row=button('',()=>mention(bot.handle),'teamLine')
    row.append(avatar(bot.handle,true),el('span','@'+bot.handle))
    row.title='Mencionar @'+bot.handle
    return row
  }),...state.agents.map(name=>{
    const row=el('div','','teamLine')
    row.append(avatar(name,true),el('span',name==='GrokBot'?'Grok · plano':name),el('small',name==='Atlas'?'Local':state.transports?.[name]||'API'))
    return row
  }))
  renderBoard()
  if(view==='agents')settings()
  if (view==='chat')renderMessages(prior!==data.messages.at(-1)?.id)
  const next=state.tasks.find(t=>t.id===selected)
  if(dialog.open && old && next && old.history.length!==next.history.length){
    if(old.status==='running')openTask(selected)
    else $('#problem').textContent='Alterado em outra janela. Reabra o cartão antes de decidir.'
  }
}
async function command(data,done){
  if(submitting)return
  submitting=true
  try{
    const result=await api('commands',data)
    await refresh()
    done?.(result.id)
  }catch(e){showError(e.message)}
  finally{submitting=false}
}
function statusOf(task){return task.status==='running'?'working':task.status}
function renderBoard(){
  const root=$('#board')
  const query=$('#search').value.trim().toLowerCase()
  root.replaceChildren()
  root.classList.toggle('single',view==='review')
  for(const [status,title] of Object.entries(statuses)){
    if(view==='review'&&status!=='review')continue
    const column=el('section','','column '+status)
    const tasks=state.tasks.filter(t=>statusOf(t)===status&&(!$('#category').value||t.tag===$('#category').value)&&(t.title+' '+t.id).toLowerCase().includes(query))
    const head=el('h3')
    head.append(el('span','','dot'),el('span',title),el('small',tasks.length))
    column.append(head)
    if(!tasks.length)column.append(el('div',query?'Nenhum resultado':'Sem tarefas','empty'))
    for(const t of tasks){
      const card=button('',()=>openTask(t.id),'card')
      const top=el('div','','bar')
      top.append(el('code',t.id),el('span','','grow'),el('span',t.tag||'Produto','tag t'+tags.indexOf(t.tag)))
      card.append(top)
      if(t.tag==='Design'&&t.status==='working'){
        const art=svg('svg',{class:'art',viewBox:'0 0 360 132','aria-hidden':'true'})
        svg('use',{href:'#lines'},art)
        card.append(art)
      }
      const foot=el('div','','bar foot')
      const who=t.agent||t.owner||'Local'
      foot.append(avatar(who,!!t.agent),el('span',who),el('span','','grow'))
      if(t.history.length)foot.append(icon('clock-3'),el('span',t.history.length))
      if(t.status==='running')foot.append(el('span','Gerando…','pulse'))
      card.append(el('b',t.title),foot)
      column.append(card)
    }
    if(status==='queued'){
      const add=button('Adicionar tarefa',newTask,'quick')
      add.prepend(icon('plus'))
      column.append(add)
    }
    root.append(column)
  }
}
$('#search').oninput=$('#category').onchange=renderBoard
for(const id of ['grid','list'])$('#'+id).onclick=()=>{
  $('#board').classList.toggle('list',id==='list')
  for(const x of ['grid','list'])$('#'+x).classList.toggle('active',id===x)
}
document.onkeydown=e=>{
  if(e.key==='/'&&!dialog.open&&!$('#project').hidden&&!['INPUT','TEXTAREA'].includes(e.target.tagName)){e.preventDefault();$('#search').focus()}
  if(e.key==='Escape')$('#shell').classList.remove('expanded')
}
function openTask(id){
  const t=state.tasks.find(t=>t.id===id)
  if(!t)return
  modal(id+'  /  '+statuses[statusOf(t)],t.title)
  selected=id
  const detail=$('#detail')
  const version=t.history.length
  const act=(action,extra={})=>command({id,action,version,...extra},()=>{
    if(!dialog.open||selected!==id)return
    if(action==='start')openTask(id)
    else dialog.close()
  })
  detail.append(el('small','#engenharia  ·  '+(t.tag||'Produto')+'  ·  '+(t.owner||'Local')))
  for(const event of t.history){
    const line=el('div','','history')
    line.append(el('strong',event.actor),el('span',labels[event.action]))
    if(event.note)line.append(el('p',event.note))
    detail.append(line)
  }
  const row=el('div','','bar actions')
  if(t.status==='queued'){
    const agent=el('select')
    agent.setAttribute('aria-label','Agente')
    for(const a of state.agents)agent.add(new Option(a==='GrokBot'?'Grok · plano':a,a))
    if(state.admin)for(const bot of state.bots.filter(b=>b.board))agent.add(new Option('@'+bot.handle,'@'+bot.handle))
    const hint=el('p')
    const start=button('',()=>act(agent.value.startsWith('@')?'delegate':'start',{agent:agent.value}),'primary')
    agent.onchange=()=>{
      if(agent.value.startsWith('@')){
        start.textContent='Delegar a '+agent.value
        hint.textContent='O cartão ficará em andamento e o bot receberá uma menção. A entrega passará pela revisão da equipe.'
        return
      }
      start.textContent='Iniciar com '+(agent.value==='GrokBot'?'Grok':agent.value)
      hint.textContent=agent.value==='Atlas'?'Atlas usa regras locais. Aprovar o plano encerra o cartão.':'O título e o último ajuste serão enviados ao provedor. '+(agent.value==='OpenBot'||state.transports?.[agent.value]==='MCP'?'A tarefa pode ter custo. Use um agente isolado, sem acesso a arquivos sensíveis.':'A chamada pode ter custo.')
    }
    agent.onchange()
    const run=el('div','','bar actions')
    run.append(agent,start)
    detail.append(hint,run)
    row.append(button('Assumir tarefa',()=>act('take')),button('Concluir manualmente',()=>act('complete')))
  }else if(t.status==='working'){
    row.append(button('Voltar à fila',()=>act('return')),button('Concluir tarefa',()=>act('complete'),'primary'))
  }else if(t.status==='running'){
    detail.append(el('p','Aguardando a resposta de '+(t.agent||'Atlas')+'…'))
  }else if(t.status==='review'){
    const note=el('textarea')
    note.placeholder='Descreva o ajuste que deseja pedir'
    note.setAttribute('aria-label','Ajustes solicitados')
    note.maxLength=800
    detail.append(note)
    row.append(button('Pedir ajustes',()=>note.value.trim()?act('revise',{text:note.value}):note.focus()),button('Aprovar',()=>act('approve'),'primary'))
  }
  detail.append(row)
  dialog.scrollTop=dialog.scrollHeight
}
function create(data){
  command({action:'create',...data},id=>{
    if(view!=='chat')go('board')
    openTask(id)
  })
}
function newTask(){
  modal('MARACUJÁ CORE','Nova tarefa')
  const title=el('textarea')
  title.placeholder='O que precisa ser feito?'
  title.maxLength=800
  title.setAttribute('aria-label','Título da tarefa')
  const category=el('select')
  category.setAttribute('aria-label','Categoria')
  for(const tag of tags)category.add(new Option(tag,tag))
  category.value=$('#category').value||'Produto'
  const row=el('div','','bar actions')
  row.append(category,button('Publicar e criar tarefa',()=>title.value.trim()?create({text:title.value,tag:category.value}):title.focus(),'primary'))
  $('#detail').append(el('small','A tarefa também será publicada em #engenharia.'),title,row)
  title.focus()
}
$('#new').onclick=newTask
function renderMessages(scroll=true){
  const list=$('#messages')
  const end=list.scrollHeight-list.scrollTop-list.clientHeight<60
  list.replaceChildren()
  if(!state.messages.length)list.append(el('p','Escreva a primeira mensagem do canal.'))
  for(const m of state.messages){
    const item=el('article')
    const body=el('div')
    const action=m.related?button('Abrir '+m.related,()=>openTask(m.related)):button('Criar tarefa',()=>create({source:m.id}))
    item.id='message-'+m.id
    if(m.replyTo){
      const parent=state.messages.find(msg=>msg.id===m.replyTo)
      body.append(el('small',parent?'↳ '+parent.author+' · '+parent.text.slice(0,65):'↳ Mensagem '+m.replyTo,'replyRef'))
    }
    const msg=el('p')
    for(const part of m.text.split(/(@[a-z0-9_-]+)/gi)){
      if(part.startsWith('@')&&state.bots.some(b=>b.handle===part.slice(1).toLowerCase()))msg.append(el('mark',part))
      else msg.append(part)
    }
    body.append(el('strong',m.author),el('time',clock.format(m.created)),msg)
    if(m.bot&&state.bots.some(b=>'@'+b.handle===m.author))body.append(button('Mencionar',()=>mention(m.author.slice(1))))
    if(!m.bot||m.related)body.append(action)
    item.append(avatar(m.author,m.bot),body)
    list.append(item)
  }
  if(scroll&&end)list.scrollTop=list.scrollHeight
}
const input=$('#send textarea')
$('#send').onsubmit=e=>{
  e.preventDefault()
  const text=input.value
  if(text.trim())command({action:'message',text},()=>{
    if(input.value===text)input.value=''
    $('#messages').scrollTop=$('#messages').scrollHeight
  })
}
input.onkeydown=e=>{
  if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();$('#send').requestSubmit()}
}
function mention(handle){
  go('chat')
  input.value+=(input.value&&!input.value.endsWith(' ')?' ':'')+'@'+handle+' '
  input.focus()
}
function copyField(label,text){
  const wrap=el('label',label)
  const line=el('div','','bar copyLine')
  const field=el('input')
  field.value=text
  field.readOnly=true
  field.onclick=()=>field.select()
  const copy=button('Copiar',async()=>{
    try{await navigator.clipboard.writeText(text);copy.textContent='Copiado'}
    catch{field.select()}
  })
  line.append(field,copy)
  wrap.append(line)
  return wrap
}
async function changeBot(body,b){
  b.disabled=true
  try{
    const data=await api('bots',body)
    if(data.token){
      modal('CONECTOR MCP','Conectar @'+data.handle)
      $('#detail').append(el('p','Na plataforma de origem, adicione um servidor MCP por HTTP ao bot existente. Restrinja o conector a esse bot.'),
        copyField('Endereço do servidor',location.origin+'/mcp'),
        copyField('Cabeçalho Authorization','Bearer '+data.token),
        el('p','A chave só aparece agora. Se houver um campo de token, cole apenas a parte depois de Bearer.'),
        el('p','Peça ao bot para consultar maracuja_members e conferir sua identidade. Para acompanhar menções, configure uma rotina com maracuja_inbox.'),
        button('Concluir',()=>dialog.close(),'primary'))
    }else dialog.close()
    await refresh()
  }catch(e){showError(e.message)}
  finally{b.disabled=false}
}
function addBot(){
  modal('EQUIPE','Conectar um bot existente')
  const handle=el('input')
  handle.placeholder='ex. arquiteto'
  handle.maxLength=24
  handle.autocomplete='off'
  handle.setAttribute('aria-label','Identificador do bot')
  const platform=el('select')
  platform.setAttribute('aria-label','Plataforma')
  for(const name of ['OpenBot','Grok Bot','MCP'])platform.add(new Option(name,name))
  const scope=el('label','', 'scope')
  const board=el('input')
  board.type='checkbox'
  scope.append(board,el('span','Permitir leitura, criação, delegação e entrega de tarefas'))
  const submit=button('Gerar chave',()=>changeBot({action:'add',handle:handle.value,board:board.checked,platform:platform.value},submit),'primary')
  $('#detail').append(el('p','Escolha o nome para as @menções e a plataforma onde o bot já trabalha.'),handle,platform,
    el('p','O bot poderá ler o histórico de #engenharia e publicar mensagens para toda a equipe. A memória privada fica na origem.'),scope,submit)
  handle.focus()
}
function editBot(bot){
  const handle=bot.handle
  modal(bot.platform,'@'+handle)
  const buttons=el('div','','bar actions')
  for(const [action,name] of [['rotate','Trocar chave'],['revoke','Revogar acesso']]){
    const b=button(name,()=>{
      const go=button('Confirmar',()=>changeBot({action,handle},go),'primary')
      buttons.replaceChildren(button('Cancelar',()=>editBot(bot)),go)
      $('#problem').textContent=action==='rotate'?'A chave atual deixará de funcionar.':'O acesso será encerrado e o identificador ficará reservado.'
    })
    buttons.append(b)
  }
  $('#detail').append(copyField('Servidor MCP',location.origin+'/mcp'),
    el('p',bot.seen?'Último contato em '+new Date(bot.seen).toLocaleString('pt-BR'):'Aguardando o primeiro contato da plataforma.'),
    el('p',({sending:'Enviando aviso à plataforma…',accepted:'Último aviso aceito pela plataforma. A resposta pode demorar.',unknown:'Aviso sem confirmação. Confira a rotina na plataforma.'})[bot.wake]||'Sem avisos automáticos registrados.'),
    el('p','Para manter a identidade do bot, use uma chave exclusiva na plataforma de origem.'),buttons)
}
function botRoster(root){
  const head=el('div','','bar rosterHead')
  head.append(el('strong','Bots da equipe'),el('span',String(state.bots.length),'botCount'),el('div','','grow'))
  if(state.admin)head.append(button('Conectar bot',addBot,'primary'))
  root.append(head)
  if(!state.bots.length)root.append(el('p','Conecte um bot do OpenBot ou do Grok Bot para conversar em #engenharia usando @menções.'))
  for(const bot of state.bots){
    const row=el('div','','botRow bar')
    const box=el('div','','grow')
    box.append(el('strong','@'+bot.handle),el('p',bot.platform+' · '+(bot.board?'Canal e quadro':'Canal')))
    const chat=button('Mencionar',()=>mention(bot.handle))
    row.append(avatar(bot.handle,true),box,chat)
    if(state.admin)row.append(button(bot.seen?'Gerenciar':'Vincular',()=>editBot(bot)))
    root.append(row)
  }
  root.append(el('h3','Assistentes de planejamento'),el('p','Estes adaptadores geram planos para cartões. Funcionam separadamente dos bots da equipe.'))
}

function settings(){
  const root=$('#settings')
  root.replaceChildren()
  if(view==='agents'){
    botRoster(root)
    const via=state.transports||{}
    const agents={
      Atlas:'Planos por regras e resumo do quadro. Funciona offline.',
      OpenBot:via.OpenBot==='Team API'?'Conversa local com a Team API do OpenBot.':'Tarefas delegadas a um agente do openbot.run via MCP.',
      GrokBot:via.GrokBot==='MCP'?'Planejamento com Grok no servidor OpenBot.':'Planejamento com o modelo Grok via API ou OpenBot.',
      LLM:'Modelo local ou remoto compatível com Chat Completions.'
    }
    for(const [name,desc] of Object.entries(agents)){
      const enabled=state.agents.includes(name)
      const line=el('div','','line agentLine')
      const box=el('div','','grow')
      const title=el('strong',name==='GrokBot'?'Grok · plano':name)
      if(enabled&&via[name])title.append(el('small',via[name],'transport'))
      box.append(title,el('p',desc))
      line.append(avatar(name,true),box)
      if(enabled&&state.admin&&['MCP','xAI'].includes(via[name])){
        const result=el('p','','probe')
        result.setAttribute('role','status')
        box.append(result)
        const check=button('Testar conexão',async()=>{
          check.disabled=true
          result.className='probe'
          result.textContent='Verificando acesso…'
          try{
            const info=await api('agents/check',{agent:name})
            result.textContent=(info.via==='MCP'?'Agente autorizado · ':'Modelo disponível · ')+info.name+(info.busy?' · ocupado':'')
            result.classList.add('ok')
          }catch(error){
            result.textContent=error.message
            result.classList.add('error')
          }finally{check.disabled=false}
        },'checkAgent')
        check.setAttribute('aria-label','Testar conexão com '+name)
        line.append(check)
      }else{
        line.append(el('small',name==='Atlas'?'Local':enabled?'Configurado':state.admin?'Não configurado':'Somente admin'))
      }
      root.append(line)
    }
    if(state.admin)root.append(el('p','O teste consulta os agentes ou modelos disponíveis. Para pedir um plano, abra um cartão em A fazer e escolha o agente.'))
  }else{
    root.append(el('p',state.github?'Consulte as solicitações abertas pelo GitHub MCP. Somente leitura.':state.admin?'Defina GITHUB_MCP_TOKEN e GITHUB_REPO no servidor e reinicie para consultar PRs.':'Consulta disponível apenas para administradores.'))
    if(state.github){
      const results=el('div')
      root.append(button('Consultar pull requests',async e=>{
        const b=e.currentTarget
        b.disabled=true
        try{
          const {repo,items}=await api('github',{})
          results.replaceChildren(el('h3',repo+' · '+items.length+' PRs'))
          for(const item of items){
            const link=el('a','#'+item.number+'  '+item.title,'line')
            link.href=item.url;link.target='_blank';link.rel='noopener noreferrer'
            link.append(icon('arrow-up-right'))
            results.append(link)
          }
        }catch(error){showError(error.message)}
        finally{b.disabled=false}
      },'primary'),results)
    }
  }
}
function go(next){
  view=next
  $('#shell').classList.remove('expanded')
  for(const b of all('[data-view]'))b.classList.toggle('active',b.dataset.view===view)
  const heading={board:'Quadro de tarefas',chat:'# engenharia',review:'Revisões pendentes',agents:'Agentes',github:'GitHub'}[view]
  $('#where').textContent={board:'Projetos',chat:'Canais',review:'Revisões',agents:'Agentes',github:'GitHub'}[view]
  $('#title').textContent=heading
  document.title=heading+' · Maracujá'
  $('#new').hidden=!['board','review','chat'].includes(view)
  $('#project').hidden=!['board','review'].includes(view)
  $('#chat').hidden=view!=='chat'
  $('#settings').hidden=!['github','agents'].includes(view)
  $('#category').value=$('#search').value=''
  $('#page').scrollTop=0
  if(!$('#project').hidden)renderBoard()
  if(view==='chat'){renderMessages();$('#messages').scrollTop=$('#messages').scrollHeight;input.focus()}
  if(!$('#settings').hidden)settings()
}
for(const b of all('[data-view]'))b.onclick=()=>go(b.dataset.view)
$('#menu').onclick=()=>$('#shell').classList.toggle('expanded')
$('main').onclick=e=>{if(!e.target.closest('#menu'))$('#shell').classList.remove('expanded')}
async function boot(){
  const session=await api('session')
  first=session.first
  setup=session.setup
  if(!session.name)return loginForm()
  await refresh()
  $('#shell').hidden=false
  go('board')
  events=new EventSource('/api/events')
  events.onmessage=()=>{
    $('#connection').textContent='Conectado'
    $('#connection').classList.add('online')
    refresh().catch(e=>showError(e.message))
  }
  events.onerror=()=>{
    $('#connection').textContent='Reconectando'
    $('#connection').classList.remove('online')
    api('session').then(s=>{if(!s.name)location.reload()}).catch(()=>{})
  }
}
boot().catch(e=>showError(e.message))
