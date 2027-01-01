import {pictures} from './guide-art.mjs'

const pal=['#ffd12e','#afd584','#c7aeed','#9dcdf5','#ffaf7c','#ffd12e'];
const icons={
 right:'<path d="M3 12h17m-7-7 7 7-7 7"/>',left:'<path d="M21 12H4m7-7-7 7 7 7"/>',
 skip:'<path d="M5 19 19 5M6 5h13v13"/>',
 chat:'<path d="M6 4h12q3 0 3 3v8q0 3-3 3h-7l-6 4v-4q-3-.5-3-3V8q0-4 4-4Z"/><path d="M7 9h9M7 13h5"/>',
 todo:'<rect x="3" y="3" width="18" height="18" rx="4"/><path d="M7 9h10M7 13h6M7 17h3"/>',
 ok:'<circle cx="12" cy="12" r="9.5"/><path d="m8 12 3 3 5-6"/>',
 check:'<path d="m5 12 5 5L20 6"/>',
 bot:'<rect x="4" y="7" width="16" height="13" rx="4"/><path d="M12 7V3M10 3h4M9 12v2M15 12v2M2 12v3M22 12v3"/>',
 info:'<circle cx="12" cy="12" r="9.5"/><path d="M12 16v-4M12 8v.1"/>',
 bolt:'<path d="M13 2 4 14h7l-1 8 10-13h-8Z"/>',
 board:'<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16M15 4v16"/>'
};
// The SVG source is bundled artwork. Keep user text in the normal DOM helpers.
function artwork(source){
  const svg=source.replace('<svg ', '<svg xmlns="http://www.w3.org/2000/svg" ')
  return new DOMParser().parseFromString(svg,'image/svg+xml').documentElement
}
const ico=n=>artwork('<svg class="icon" aria-hidden="true" viewBox="0 0 24 24">'+icons[n]+'</svg>')

function add(parent,tag,text='',cls=''){
  const node=document.createElement(tag)
  node.className=cls
  node.textContent=text
  parent.append(node)
  return node
}

// The short exercise never reads a project, channel, credential or real task.
function mission(t){
  return {
    protocolVersion:'1.0',type:'mission.submit',requestId:'req-demo-1',projectId:'1',
    cardId:'MAR-1',intentId:'csv-demo',intentRevision:1,
    payload:{
      cardVersion:0,
      goal:t('Exportar só os pedidos filtrados, sem telefones.','Export only filtered orders, without phone numbers.'),
      audience:t('Equipe de vendas','Sales team'),
      success:[t('O CSV inclui os 12 pedidos das duas páginas e nenhum telefone.',
        'The CSV includes all 12 orders across both pages and no phone numbers.')],
      examples:[t('Dez pedidos na primeira página e dois na segunda.','Ten orders on the first page and two on the second.')],
      excluded:[t('Alterar ou publicar código','Changing or publishing code')],
      decisions:[{id:'pages',summary:t('Incluir todas as páginas do filtro.','Include all filtered pages.'),originRef:'example-1'}],
      requestedMode:'plan'
    }
  }
}

export async function open({state,lang,valid,visit}){
  if(document.getElementById('guide'))return
  const t=(pt,en)=>lang==='en'?en:pt
  const {name,admin,project}=state,viewer=project.role==='viewer'
  const host=add(document.body,'div')
  host.id='guide'
  const root=host.attachShadow({mode:'open'})
  const css=document.createElement('link')
  css.rel='stylesheet'
  css.href='/guide.css'
  try{
    await new Promise((resolve,reject)=>{
      css.onload=resolve
      css.onerror=reject
      root.append(css)
    })
    if(!valid()){host.remove();return}
    const dialog=add(root,'dialog')
    const label=t('Primeiros passos','Getting started')
    dialog.setAttribute('aria-label',label)
    dialog.lang=lang==='en'?'en':'pt-BR'
    const main=add(dialog,'main')
    const head=add(main,'header')
    head.id='outside'
    const group=add(head,'div','','headgroup')
    const brand=add(group,'span','','brand')
    const icon=add(brand,'img')
    icon.alt=''
    icon.src='/favicon.svg'
    brand.append('maracujá')
    add(group,'span',label,'guide')
    const deck=add(main,'section')
    deck.id='deck'
    const sheet=add(deck,'div')
    const art=add(sheet,'figure','','art')
    art.setAttribute('aria-hidden','true')
    const content=add(sheet,'div','','text')
    const tag=add(content,'div','','tag')
    const article=add(content,'div')
    const actions=add(content,'footer')
    const nav=add(main,'nav')
    nav.setAttribute('aria-label',t('Ir para um card','Jump to a card'))
    const note=add(main,'p','','demo')
    const topics=t(['Visão geral','Projeto','Agentes','T3 Code','Malinois','Na prática'],
      ['Overview','Project','Agents','T3 Code','Malinois','Practice'])
    const tags=t(['Boas-vindas','Projeto e equipe','Agentes','Conectores · T3 Code','Malinois · JSON 1.0','Na prática'],
      ['Welcome','Project and team','Agents','Connectors · T3 Code','Malinois · JSON 1.0','Practice'])
    const story=t('Quero baixar em CSV só os pedidos filtrados, sem os telefones dos clientes.',
      'I want a CSV with just the filtered orders, without customer phone numbers.')
    const key='maracuja.guide.'+name
    const visited=new Set()
    let pos=0,stage=0,detail=false,profile=0,shared=true,grant=0,simulated=false
    // Resume only the step and exercise. Never persist form or connection data.
    try{
      const saved=localStorage.getItem(key)
      if(/^[0-5]:[0-5]$/.test(saved)){
        pos=Number(saved[0])
        stage=Number(saved[2])
      }
    }catch{}
    const save=()=>{
      try{
        if((stage===5&&pos===5)||(!pos&&!stage))localStorage.removeItem(key)
        else localStorage.setItem(key,pos+':'+stage)
      }catch{}
    }
    const leave=page=>{
      dialog.close()
      if(page)visit(page)
    }
    const button=(area,title,action,cls='link',glyph='right')=>{
      const b=add(area,'button',title,cls)
      b.type='button'
      if(glyph==='left')b.prepend(ico(glyph))
      else if(glyph)b.append(ico(glyph))
      b.onclick=action
      return b
    }
    const skip=button(head,'',()=>leave(pos===5?'board':null),'skip','')
    skip.id='skip'
    const title=text=>add(article,'h1',text)
    const desc=text=>add(article,'p',text,'desc')
    const hint=text=>add(article,'p',text,'micro')
    const sample=()=>add(article,'div','','sample')
    const line=(parent,name,value)=>{
      const row=add(parent,'div','','entry')
      add(row,'b',name)
      add(row,'span',value)
    }
    const select=(label,choices,current,choose)=>{
      const wrap=add(article,'label','','group')
      add(wrap,'span',label,'label')
      const input=add(add(wrap,'span','','select'),'select')
      choices.forEach((v,i)=>input.add(new Option(v,String(i))))
      input.selectedIndex=current
      input.onchange=()=>choose(input.selectedIndex)
    }
    const openExample=()=>{detail=true;render()}
    const jump=n=>{pos=n;detail=false;render()}
    const previous=()=>jump(detail?pos:pos-1)
    const back=(action=previous,text=t('Voltar','Back'))=>button(actions,text,action,'back','left')
    const next=(text,action=()=>jump(pos+1),glyph='right')=>button(actions,text,action,'main',glyph)
    function welcome(){
      const heading=title(t('Seu time e seus agentes, ','Your team and your agents, '))
      const swash=add(heading,'span',t('juntos.','together.'),'swash')
      swash.append(artwork('<svg aria-hidden="true" viewBox="0 0 170 18" preserveAspectRatio="none"><path fill="#ffd12e" d="M2 10 Q70 -2 167 5 L163 13 Q89 9 10 18 Z"/></svg>'))
      desc(t('No Maracujá, vocês discutem uma ideia no canal, transformam a decisão em tarefa e revisam a entrega no quadro.',
        'In Maracujá, discuss an idea in a channel, turn the decision into a task and review the result on your board.'))
      const trail=add(article,'div','','trail')
      const names=t(['Conversa','Tarefa','Revisão'],['Chat','Task','Review'])
      for(const [i,glyph] of ['chat','todo','ok'].entries()){
        if(i)trail.append(ico('right'))
        add(trail,'span',names[i]).prepend(ico(glyph))
      }
      next(t('Começar','Start'))
    }
    function team(){
      title(admin?t('Escolha o projeto.','Choose a project.'):t('Seu lugar na equipe.','Your place on the team.'))
      desc(t('Use o menu para trocar de projeto. Cada um tem sua equipe, seus canais e seu quadro.',
        'Switch projects from the menu. Each has its own team, channels and board.'))
      const box=sample()
      line(box,t('Membro','Member'),t('Conversa, cria e revisa tarefas.','Chats, creates tasks and reviews work.'))
      line(box,t('Observador','Viewer'),t('Lê os canais e o quadro.','Can read the channels and board.'))
      if(admin){
        hint(t('Você já tem o canal #engenharia. Para convidar pessoas, abra Acessos.',
          'Your first project includes #engenharia. Invite people from Access.'))
        const links=add(article,'div','','links')
        button(links,t('Abrir Acessos','Open Access'),()=>leave('access'))
        button(links,t('Novo projeto','New project'),()=>leave('project'))
      }else hint(viewer?t('Você entrou como observador. Peça a quem administra o projeto para mudar seu acesso.',
        'You joined as a viewer. Ask your administrator to change your access.'):
        t('Você entrou como membro. Abra um canal para começar a conversa.','You joined as a member. Open a channel to start a conversation.'))
      back()
      next(t('Ver agentes','Meet agents'))
    }
    function agents(){
      if(detail){
        title(admin?t('Como trazer um bot','Connect a bot'):t('Acesso dos agentes','Agent access'))
        if(admin)desc(t('Em Agentes, escolha Conectar bot e selecione a plataforma. Defina o nome e o identificador, como @luma.',
          'Choose Connect bot in Agents, select a platform, then set a name and a handle such as @luma.'))
        else if(project.proposals&&!viewer)desc(t('Em Agentes, use Solicitar bot. Quem administra revisa o acesso antes da conexão.',
          'Use Request bot in Agents. Your administrator reviews the request before you connect.'))
        else desc(t('Você pode consultar os agentes do projeto. Peça ao administrador para conectar um novo bot.',
          'You can view project agents. Ask an administrator to connect a new bot.'))
        const box=sample()
        line(box,'OpenBot',t('Cole uma vez no agente e autorize os acessos. O teste confirma o webhook.',
          'Paste once in the agent and grant access. The test confirms automatic replies.'))
        line(box,'T3 Code',t('Ative o motor no bot para responder a menções.',
          'With T3 connected, select the bot’s automatic engine for mention replies.'))
        hint(t('O perfil orienta a resposta. A permissão define se o bot pode publicar ou atuar no quadro.',
          'Profiles guide replies. Permissions control posting, task creation, delegation and submission for review.'))
        button(article,t('Abrir Agentes','Open Agents'),()=>leave('agents'))
      }else{
        title(t('Defina o papel do bot.','Choose a bot role.'))
        desc(t('Lia quer exportar pedidos em CSV. Mude o perfil de @luma e veja como ela pode ajudar.',
          'Lia wants a CSV of orders. Change @luma’s profile to see how she could help.'))
        const voices=t(['O CSV deve incluir só a página atual ou todos os pedidos filtrados?',
          'Posso verificar como o filtro funciona e onde excluir o telefone da exportação.',
          'Posso comparar o que a equipe precisa na planilha com os campos disponíveis.',
          'Vou conferir a lista de pedidos e procurar telefones no arquivo exportado.'],
          ['Should the CSV include the current page or every filtered order?',
           'I can check how the filter works and where to exclude phone numbers.',
           'I can compare the team’s needs with the available fields.',
           'I’ll check the order list and look for phone numbers in the exported file.'])
        select(t('Perfil rápido de @luma','Quick profile for @luma'),
          t(['PM / Triagem','Dev / Arquiteto','Pesquisa / Suporte','Revisor de Código'],
            ['PM / Triage','Developer / Architect','Research / Support','Code reviewer']),
          profile,i=>{profile=i;voice.textContent=voices[i]})
        const box=sample()
        const owner=add(box,'div','','owner')
        add(owner,'span','','pic').append(ico('bot'))
        owner.append('@luma')
        add(owner,'small',t('Exemplo de resposta','Sample reply'))
        const voice=add(box,'p',voices[profile])
        voice.setAttribute('aria-live','polite')
        button(article,t('Conexão e permissões','Connection and permissions'),openExample)
      }
      back()
      next(t('Ver T3 Code','See T3 Code'))
    }
    function t3(){
      const connected=!!state.t3?.connected
      if(!detail){
        title(connected?t('O T3 Code está conectado.','T3 Code is connected.'):
          admin?t('Conecte o T3 Code.','Connect T3 Code.'):t('Como funciona o T3 Code?','How does T3 Code work?'))
        desc(t('Use o T3 para iniciar e acompanhar tarefas de código. Este passo é opcional.',
          'Use T3 to start and follow coding tasks. This step is optional.'))
        if(admin&&!connected){
          const list=add(article,'ol','','tips')
          const steps=t(['No T3, abra Settings → Access → Something else… e use Get code.',
            'Em Integrações, escolha Conectar T3 Code. Insira a URL HTTPS com /mcp e o código. Confira o compartilhamento antes de conectar.',
            'Em Permissões, escolha quais bots podem propor ou executar tarefas.'],
            ['In T3, open Settings → Access → Something else…, choose the access level, then Get code.',
             'In Integrations → Connect T3 Code, enter the HTTPS URL ending in /mcp and the code. Review sharing, then test and connect.',
             'Under Permissions, choose which bots can propose or run tasks.'])
          steps.forEach((text,i)=>{
            const item=add(list,'li')
            add(item,'i',String(i+1)).setAttribute('aria-hidden','true')
            add(item,'span',text)
          })
        }else{
          const box=sample()
          line(box,t('Conexão','Connection'),t('Quem administra conecta o ambiente e define quais projetos podem usá-lo.',
            'An administrator connects the environment and controls which projects can use it.'))
          line(box,t('Permissões','Permissions'),t('Cada projeto define quais bots podem propor ou iniciar execuções.',
            'Each project controls which bots can propose or start runs.'))
          hint(t('Responder a menções pelo T3 exige ativar o motor em Agentes → Gerenciar.',
            'To reply to mentions through T3, enable the engine under Agents → Manage.'))
        }
        const links=(admin||!connected)&&add(article,'div','','links')
        if(!connected)button(links,simulated?t('Rever simulação','Review simulation'):t('Simular conexão','Simulate connection'),openExample)
        if(admin)button(links,connected?t('Abrir permissões do T3','Open T3 permissions'):
          t('Abrir Integrações','Open Integrations'),()=>leave('t3'))
      }else if(!simulated){
        title(t('Pareamento do T3 Code','Pairing T3 Code'))
        desc(t('Exemplo local. Os campos são fictícios e não aceitam credenciais.',
          'Local example. These sample fields do not accept credentials.'))
        const fields=add(article,'div','','pair')
        for(const [text,value] of [[t('URL MCP do T3 Code','T3 Code MCP URL'),'https://t3.example/mcp'],
          [t('Código de aprovação','Approval code'),'••••••••']]){
          const label=add(fields,'label','','group')
          add(label,'span',text,'label')
          const input=add(label,'input')
          input.readOnly=true
          input.value=value
        }
        const check=add(article,'label','','check')
        const input=add(check,'input')
        input.type='checkbox'
        input.checked=shared
        check.append(t('Compartilhar com todos os projetos','Share with all projects'))
        const status=hint('')
        status.role='status'
        const update=()=>{
          shared=input.checked
          status.textContent=shared?t('Cada projeto mantém as próprias permissões de bots.','Each project retains its own bot permissions.'):
            t('Só o projeto selecionado usaria esta conexão.','Only the selected project would use this connection.')
        }
        input.onchange=update
        update()
        back()
        next(t('Simular teste','Simulate test'),()=>{simulated=true;render()},'bolt')
        return
      }else{
        title(t('Quem pode executar?','Who can run tasks?'))
        desc(shared?t('Teste simulado com sucesso. Conexão compartilhada.','Simulated test passed. Shared connection.'):
          t('Teste simulado com sucesso. Conexão apenas neste projeto.','Simulated test passed. Project-only connection.'))
        const effects=t(['@luma não pode propor nem iniciar execuções no T3 Code.',
          '@luma propõe a execução. Um administrador confere o pedido e o destino antes de aprovar.',
          '@luma pode iniciar execuções sem aprovação prévia. Cada execução pode gerar custo.'],
          ['@luma cannot propose or start T3 Code runs.',
           '@luma proposes a run. An administrator reviews the request and target before approving.',
           '@luma can start runs without prior approval. Each run may incur a charge.'])
        select(t('Permissão simulada de @luma','Simulated permission for @luma'),
          t(['Sem acesso','Propor (com aprovação humana)','Execução direta'],['No access','Propose (human approval)','Direct execution']),
          grant,i=>{grant=i;effect.textContent=effects[i]})
        const effect=add(sample(),'p',effects[grant])
        effect.setAttribute('aria-live','polite')
        hint(t('A permissão para executar tarefas é independente do motor de respostas a menções.',
          'Permissions to run tasks are separate from the mention reply engine.'))
        back(()=>{simulated=false;render()},t('Pareamento','Pairing'))
        next(t('Ver Malinois','See Malinois'))
        return
      }
      back()
      next(t('Ver Malinois','See Malinois'))
    }
    function malinois(){
      if(detail){
        const example=mission(t)
        title(t('Uma missão de exemplo','A sample mission'))
        desc(t('A equipe escolheu exportar todas as páginas. O pedido ao Malinois seria de planejamento.',
          'The team chose to export all pages. The request to Malinois would be for a plan.'))
        const box=sample()
        line(box,t('Objetivo','Goal'),example.payload.goal)
        line(box,t('Prova','Evidence'),example.payload.success[0])
        line(box,t('Limite','Limit'),t('Alterar código exige autorização separada.','Code changes need separate authorization.'))
        const details=add(article,'details')
        add(details,'summary',t('Ver exemplo em JSON 1.0','View JSON 1.0 example'))
        add(details,'pre',JSON.stringify(example,null,2))
      }else{
        title(t('Missões no Malinois.','Missions in Malinois.'))
        desc(t('A equipe define o resultado. O Malinois poderia investigar, montar um plano e trazer decisões e evidências para revisão.',
          'Your team defines the outcome. Malinois could investigate, prepare a plan and bring back decisions and evidence for review.'))
        const box=sample()
        const owner=add(box,'div','Lia','owner')
        add(owner,'small','#engenharia')
        add(box,'p',story)
        button(article,t('Ver a missão de exemplo','View sample mission'),openExample)
        hint(t('O formato JSON 1.0 está definido. O envio direto ao Malinois ainda não está disponível.',
          'The JSON 1.0 format is defined. Direct submission to Malinois is not available yet.'))
      }
      back()
      next(t('Praticar','Practice'))
    }
    function practice(){
      const titles=t([viewer?'Da conversa à tarefa.':'Crie a primeira tarefa.','A conversa virou tarefa.',
        'Confira a entrega.','O ajuste volta à equipe.','Confira a correção.','Entrega revisada.'],
        [viewer?'From chat to task.':'Create your first task.','From chat to task.',
          'Review the result.','The team gets feedback.','Check the fix.','Review complete.'])
      const labels=t([viewer?'Ver tarefa':'Criar tarefa','Simular entrega',viewer?'Ver ajuste':'Pedir ajuste','Simular correção',
        viewer?'Ver conclusão':'Aprovar e concluir','Ver o quadro'],
        [viewer?'View task':'Create task','Simulate delivery',viewer?'View feedback':'Request changes','Simulate fix',
          viewer?'View outcome':'Approve and finish','View board'])
      title(titles[stage])
      const context=t(['Em #engenharia, Criar tarefa mantém o vínculo com a mensagem de origem.',
        'Em A fazer, alguém pode pegar a tarefa. Um administrador também pode passá-la a um bot autorizado.',
        'A equipe combinou 12 pedidos em duas páginas e nenhum telefone. Compare com o CSV de exemplo.',
        'Explique o que ficou faltando. Quem fez a entrega pode enviar uma nova versão.',
        'A equipe enviou uma nova versão do CSV. Confira os dois critérios antes de aprovar.',
        'O card preserva a mensagem, o ajuste e a entrega aceita.'],
        ['In #engenharia, Create task keeps a link to the original message.',
         'Someone can pick up the task in To do. An administrator can also assign it to an authorized bot.',
         'Your team agreed on 12 orders across two pages and no phone numbers. Check the sample CSV.',
         'Describe what is missing. The person who submitted the work can send a new version.',
         'The team submitted a revised CSV. Check both criteria before approval.',
         'The card keeps the original message, feedback and accepted result.'])
      desc(context[stage])
      const box=sample()
      if(!stage){
        const owner=add(box,'div','Lia','owner')
        add(owner,'small','#engenharia')
      }else{
        const states=t(['','A fazer','Em revisão','Em andamento','Em revisão','Concluído'],
          ['','To do','In review','In progress','In review','Done'])
        add(add(box,'div','MAR-1','taskhead'),'span',states[stage],'chip '+(stage===5?'good':'wait'))
      }
      if(stage<=1)add(box,'p',story)
      if(stage===2||stage===4){
        line(box,t('Pedidos','Orders'),stage===2?t('10 de 12, só a primeira página.','10 of 12, first page only.'):
          t('12 de 12, nas duas páginas.','12 of 12, across both pages.'))
        line(box,t('Telefones','Phones'),t('Nenhuma coluna de telefone.','No phone column.'))
      }
      if(stage===3)add(box,'p',t('Inclua as duas páginas do filtro. Faltaram dois dos 12 pedidos no arquivo.',
        'Include both pages of filtered orders. The file is missing two of the 12 orders.'))
      if(stage===5)add(box,'p',t('CSV com os 12 pedidos filtrados, sem telefones.','CSV with all 12 filtered orders and no phone numbers.'))
      if(!stage)hint(viewer?t('Você acompanha o exemplo como observador.','Follow this example as a viewer.'):
        t('Experimente aqui. Nenhuma tarefa real será criada.','Try it here. No real task will be created.'))
      if(stage===2)hint(t('Faltaram dois pedidos. É hora de pedir um ajuste.','Two orders are missing. Time to request changes.'))
      if(stage===5)hint(t('Integrar ou publicar código exige uma decisão separada.','Merging or publishing code requires a separate decision.'))
      back(()=>{if(stage){stage--;render()}else jump(4)})
      next(labels[stage],()=>{if(stage===5)leave('board');else{stage++;render()}},stage===5?'board':stage===4?'check':'right')
    }
    function render(){
      tag.replaceChildren()
      add(tag,'span','0'+(pos+1)+' / 06','count')
      add(tag,'i')
      tag.append(tags[pos])
      skip.textContent=pos===5?t('Ver quadro','View board'):t('Pular guia','Skip guide')
      skip.append(ico('skip'))
      dialog.style.setProperty('--tint',pal[pos])
      sheet.className='sheet s'+pos+(pos===0?' welcome':'')+(detail||pos===3?' compact':'')
      article.className='article'+(pos===0?' start':'')
      actions.className='actions'+(pos===0?' start':'')
      article.replaceChildren()
      actions.replaceChildren()
      art.replaceChildren(artwork(pictures[pos]))
      ;[welcome,team,agents,t3,malinois,practice][pos]()
      const h=article.querySelector('h1')
      h.tabIndex=-1
      nav.replaceChildren()
      topics.forEach((topic,i)=>{
        const b=button(nav,'',()=>jump(i),'','')
        b.setAttribute('aria-label',(i+1)+t(' de 6, ',' of 6, ')+topic)
        if(i===pos)b.setAttribute('aria-current','step')
        const step=add(b,'i',String(i+1))
        step.setAttribute('aria-hidden','true')
        if(visited.has(i)&&i!==pos)step.replaceChildren(ico('check'))
        add(b,'span',topic)
      })
      visited.add(pos)
      save()
      note.textContent=pos===5||detail?t('Exemplo fictício · Nenhum dado será enviado','Local example · No data will be sent'):
        t('Retome em Perfil → Primeiros passos','Resume from Profile → Getting started')
      if(dialog.open){
        dialog.scrollTop=0
        h.focus({preventScroll:true})
        sheet.classList.add('entrance')
      }
    }
    dialog.oncancel=e=>{
      if(detail){e.preventDefault();previous()}
    }
    dialog.onclose=()=>host.remove()
    dialog.onkeydown=e=>{
      e.stopPropagation()
      if(e.altKey||e.ctrlKey||e.metaKey||e.shiftKey||e.target.matches('input,select,textarea'))return
      if(e.key==='ArrowRight'&&pos<5){e.preventDefault();jump(pos+1)}
      if(e.key==='ArrowLeft'&&pos>0){e.preventDefault();previous()}
    }
    render()
    dialog.showModal()
    article.querySelector('h1').focus({preventScroll:true})
  }catch(err){
    host.remove()
    throw err
  }
}
