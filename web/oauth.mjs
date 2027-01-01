import './i18n.mjs'
const root=document.getElementById('oauthRoot')
const errBox=document.getElementById('oauthErr')
const params=Object.fromEntries(new URLSearchParams(location.search))
const el=(tag,text='',cls='')=>{
  const n=document.createElement(tag)
  if(text)n.textContent=text
  if(cls)n.className=cls
  return n
}
const fail=msg=>{errBox.textContent=msg||''}
async function post(path,body){
  const res=await fetch('/api/'+path,{
    method:'POST',
    headers:{'Content-Type':'application/json'},
    body:JSON.stringify(body)
  })
  const data=await res.json().catch(()=>({}))
  if(!res.ok)throw Object.assign(Error(data.error||'Não foi possível concluir.'),{status:res.status,data})
  return data
}
function suggestHandle(text){
  return text.normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase()
    .replace(/[^a-z0-9_-]+/g,'-').replace(/^[^a-z]+/,'').replace(/[-_]+$/,'').slice(0,24)
}
function showLogin(){
  fail('')
  const form=el('form','','fields')
  const h=el('h1','Entre no Maracujá','oauthTitle')
  const uLabel=el('label','Login','field'),uIn=el('input');uIn.required=true;uIn.autocomplete='username';uLabel.append(uIn)
  const pLabel=el('label','Senha','field'),pIn=el('input');pIn.type='password';pIn.required=true;pIn.autocomplete='current-password';pLabel.append(pIn)
  const tLabel=el('label','Código 2FA (se ativo)','field'),tIn=el('input');tIn.autocomplete='one-time-code';tIn.placeholder='000000';tLabel.append(tIn)
  tLabel.hidden=true
  const btn=el('button','Entrar e continuar','oauthDark')
  form.append(h,el('p','Faça login para escolher qual bot conectar. Nenhuma chave será enviada pelo chat.','note'),uLabel,pLabel,tLabel,btn)
  form.onsubmit=async e=>{
    e.preventDefault();fail('');btn.disabled=true
    try{
      const body={name:uIn.value.trim(),password:pIn.value}
      if(!tLabel.hidden&&tIn.value.trim())body.totp=tIn.value.trim()
      const res=await post('session',body)
      if(res.needTotp){tLabel.hidden=false;tIn.focus();btn.disabled=false;return}
      await start()
    }catch(err){fail(err.message);btn.disabled=false}
  }
  root.replaceChildren(form)
  uIn.focus()
}
function showConsent(info){
  fail('')
  const form=el('form','','fields')
  const title=el('h1',info.clientName+' quer se conectar','oauthTitle')
  const sub=el('p','Conectado como '+info.user+'. Retorno para '+info.redirectHost+'. Nenhuma chave passa pelo chat.','note')
  if(!info.projects.length){
    root.replaceChildren(title,sub,el('p','Sua conta não tem permissão para conectar bots em nenhum projeto.','error'))
    return
  }
  const pLabel=el('label','Projeto','field'),pSel=el('select')
  pSel.translate=false
  for(const p of info.projects)pSel.add(new Option(p.name,String(p.id)))
  if(info.defaultProjectId&&info.projects.some(p=>p.id===info.defaultProjectId))pSel.value=String(info.defaultProjectId)
  pLabel.append(pSel)

  const bLabel=el('label','Qual bot autorizar?','field'),bSel=el('select')
  bLabel.append(bSel)

  const newBox=el('div','','fields oauthSub')
  const dLabel=el('label','Nome de exibição','field'),dIn=el('input');dIn.placeholder='Ex. '+info.clientName;dIn.maxLength=64;dLabel.append(dIn)
  const hLabel=el('label','Identificador (@menção)','field'),hIn=el('input');hIn.placeholder='ex-bot';hIn.maxLength=24;hLabel.append(hIn)
  const boardWrap=el('label','','check'),boardIn=el('input');boardIn.type='checkbox';boardIn.checked=true
  boardWrap.append(boardIn,el('span','Pode mexer nas tarefas'))
  newBox.append(dLabel,hLabel,boardWrap)
  let customHandle=false
  dIn.oninput=()=>{if(!customHandle)hIn.value=suggestHandle(dIn.value)}
  hIn.oninput=()=>{customHandle=!!hIn.value}

  const wakeWrap=el('label','','check'),wakeIn=el('input');wakeIn.type='checkbox';wakeIn.checked=true
  const wakeText=el('span')
  wakeWrap.append(wakeIn,wakeText)

  const syncBots=(preferDefault=false)=>{
    const proj=info.projects.find(p=>String(p.id)===pSel.value)||info.projects[0]
    bSel.replaceChildren()
    for(const b of proj.bots){
      const label='@'+b.handle+(b.displayName?' ('+b.displayName+')':'')+' · '+b.platform+(b.unconnected?' · aguardando 1ª conexão':'')
      bSel.add(new Option(label,b.handle))
    }
    if(proj.canCreate)bSel.add(new Option('+ Criar novo bot neste projeto','__new__'))
    if(!bSel.options.length)bSel.add(new Option('Nenhum bot disponível',''))
    if(preferDefault&&info.defaultHandle&&proj.bots.some(b=>b.handle===info.defaultHandle))bSel.value=info.defaultHandle
    syncMode()
  }
  const syncMode=()=>{
    const isNew=bSel.value==='__new__'
    const bot=info.projects.find(p=>String(p.id)===pSel.value)?.bots.find(b=>b.handle===bSel.value)
    const openbot=(bot?.platform||info.suggestedPlatform)==='OpenBot'
    wakeWrap.hidden=wakeIn.disabled=bot?.canPair===false
    wakeText.textContent=openbot?'Permitir respostas automáticas pelo OpenBot':'Permitir registrar webhook automático nos próximos 15 min'
    wakeText.append(el('small',openbot
      ?'O agente tem 15 min para parear. Só as novas menções humanas serão enviadas após o teste. O teste e as respostas podem consumir créditos.'
      :'Deixa o bot ativar respostas automáticas via maracuja_register_wake.'))
    newBox.hidden=!isNew
    hIn.required=isNew
    if(isNew&&!dIn.value&&!hIn.value){
      dIn.value=info.clientName
      hIn.value=suggestHandle(info.clientName)
    }
  }
  pSel.onchange=()=>syncBots(false)
  bSel.onchange=syncMode
  syncBots(true)

  const actions=el('div','','oauthActions')
  const deny=el('button','Recusar','oauthDeny');deny.type='button'
  const allow=el('button','Autorizar conexão','oauthPrimary');allow.type='submit'
  actions.append(deny,allow)

  const submitDecision=async action=>{
    fail('')
    allow.disabled=deny.disabled=true
    try{
      const isNew=bSel.value==='__new__'
      const payload={
        authorization:params,
        action,
        project:Number(pSel.value),
        mode:isNew?'new':'existing',
        handle:isNew?hIn.value.trim():bSel.value,
        displayName:isNew?dIn.value.trim():undefined,
        platform:isNew?info.suggestedPlatform:undefined,
        board:isNew?boardIn.checked:undefined,
        allowWake:!wakeIn.disabled&&wakeIn.checked
      }
      const res=await post('oauth/decision',payload)
      location.assign(res.redirectTo)
    }catch(err){
      fail(err.message)
      allow.disabled=deny.disabled=false
    }
  }
  deny.onclick=()=>submitDecision('deny')
  form.onsubmit=e=>{e.preventDefault();submitDecision('approve')}
  form.append(title,sub,pLabel,bLabel,newBox,wakeWrap,actions)
  root.replaceChildren(form)
}
async function start(){
  try{
    const info=await post('oauth/inspect',params)
    showConsent(info)
  }catch(err){
    if(err.status===401)return showLogin()
    root.replaceChildren(el('p',err.message,'error'))
  }
}
start()
