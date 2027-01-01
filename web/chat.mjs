// Loaded on the first visit to a conversation. No model or microphone access at startup.
export function install({$,localize,el,button,svg,modal,formBar,api,refresh,showError,showToast,get,write,clearReply,showContext}){
  const dialog=$('dialog'),composer=$('#send'),input=$('#send textarea')
  const t=localize
  const writable=()=>get().state.project.role!=='viewer'
  const touched=new Set(), drafts=new Map()
  const literal=(tag,s,cls='')=>{
    const node=el(tag,s,cls)
    node.translate=false
    return node
  }
  function icon(path){
    const node=svg('svg',{viewBox:'0 0 24 24',width:22,height:22,'aria-hidden':'true'})
    svg('path',{d:path,stroke:'currentColor','stroke-width':1.9,'stroke-linecap':'round','stroke-linejoin':'round',fill:'none'},node)
    return node
  }
  const glyphs={
    add:'M12 5v14M5 12h14',mic:'M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 10v1a7 7 0 0 0 14 0v-1M12 18v4M9 22h6',
    image:'M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2ZM4 18l5-6 4 4 3-3 5 5M15 8a1 1 0 1 0 2 0 1 1 0 1 0-2 0',
    list:'M3 6l2 2 3-4m3 2h10M3 13l2 2 3-4m3 2h10M4 20h3m4 0h10',
    ask:'M3 5q0-2 2-2h14q2 0 2 2v11q0 2-2 2h-9l-5 4v-4q-2 0-2-2ZM10 8a2 2 0 1 1 3 1.7L12 11m0 3h.01'
  }
  const file=el('input')
  file.type='file'
  file.accept='image/png,image/jpeg,image/webp'
  file.hidden=true
  file.id='chatImage'
  file.onchange=()=>{
    if(file.files[0])picture(file.files[0])
    file.value=''
  }
  input.addEventListener('paste',event=>{
    const image=[...event.clipboardData.files].find(f=>f.type.startsWith('image/'))
    if(image){event.preventDefault();picture(image)}
  })
  const menu=el('div','','add-menu')
  menu.id='attachmentOptions'
  menu.hidden=true
  const hide=()=>{menu.hidden=true;add.ariaExpanded='false'}
  const add=button('',()=>{
    if(!menu.hidden){hide();return}
    menu.hidden=false
    add.ariaExpanded='true'
    menu.querySelector('button').focus()
  },'chat-icon')
  add.id='addPart'
  add.setAttribute('aria-controls',menu.id)
  add.ariaExpanded='false'
  add.append(icon(glyphs.add))
  const mic=button('',record,'chat-icon')
  mic.id='recordAudio'
  mic.append(icon(glyphs.mic))
  function labelTools(){
    add.title=add.ariaLabel=t('Adicionar imagem ou checklist','Add image or checklist')
    mic.title=mic.ariaLabel=t('Gravar áudio','Record audio')
    if(menu.firstChild){
      menu.firstChild.lastChild.nodeValue=t('Imagem','Image')
      menu.lastChild.lastChild.nodeValue=t('Checklist','Checklist')
    }
  }
  labelTools()
  new MutationObserver(labelTools).observe(document.documentElement,{attributes:true,attributeFilter:['lang']})
  for(const [type,label,fn] of [['image',t('Imagem','Image'),()=>file.click()],['list',t('Checklist','Checklist'),listEditor]]){
    const b=button(label,()=>{hide();add.focus();fn()},'part-action')
    b.prepend(icon(glyphs[type]))
    menu.append(b)
  }
  document.addEventListener('pointerdown',e=>{if(!menu.contains(e.target)&&!add.contains(e.target))hide()})
  composer.addEventListener('keydown',e=>{if(!menu.hidden&&e.key==='Escape'){e.preventDefault();hide();add.focus()}})
  composer.addEventListener('focusout',e=>{if(e.relatedTarget&&!menu.contains(e.relatedTarget)&&e.relatedTarget!==add)hide()})
  input.before(add)
  $('#send .send').before(mic)
  composer.append(menu,file)

  let dismiss
  function shut(){
    const cleanup=dismiss
    dismiss=null
    cleanup?.()
  }
  dialog.addEventListener('close',()=>{if(!dialog.open)shut()})
  window.addEventListener('pagehide',shut)
  function panel(top,title){
    shut()
    hide()
    const {state,reply}=get(),channel=state.channelId
    const node=el('div','','rich-form')
    modal(top,title,node)
    dialog.classList.add('rich')
    const form=$('#fields')
    const active=()=>dialog.open&&node.isConnected&&get().state.channelId===channel
    const close=()=>{if(active())dialog.close()}
    const cleanup=[]
    dismiss=()=>{for(const fn of cleanup)fn()}
    const cancel=button(t('Cancelar','Cancel'),close,'act')
    const submit=button('',null,'main')
    submit.type='submit'
    submit.setAttribute('form',form.id)
    const bar=(label,fn,secondary=cancel)=>{
      submit.textContent=label
      formBar(secondary,submit)
      form.onsubmit=async e=>{
        e.preventDefault()
        if(!active()||submit.disabled)return
        submit.disabled=true
        $('#problem').textContent=''
        try{await fn()}
        catch(error){if(active())showError(error.message)}
        finally{submit.disabled=false}
      }
    }
    const original=input.value
    let token,previous
    async function send(text,fields){
      const params={text,channelId:channel,replyTo:reply?.id,...fields}
      const fingerprint=JSON.stringify([text,fields.checklist])
      if(previous!==fingerprint){token=crypto.randomUUID();previous=fingerprint}
      await api('chat',{...params,requestId:token})
      if(get().state.channelId===channel&&input.value===original&&get().reply===reply){
        write('')
        clearReply()
      }
      close()
      await refresh()
      if(get().state.channelId===channel&&get().view==='chat'){
        $('#messages').scrollTop=$('#messages').scrollHeight
        if(!dialog.open)input.focus()
      }
    }
    function caption(label){
      const wrap=el('label','','rich-caption')
      const field=el('textarea')
      field.value=original
      field.maxLength=800
      field.rows=2
      const count=el('small')
      field.oninput=()=>{count.textContent=field.value.length+' / 800'}
      field.oninput()
      wrap.append(el('span',label),field,count)
      node.append(wrap)
      return field
    }
    return {node,form,bar,active,close,cleanup,cancel,send,caption,submit}
  }
  const title=()=> '#'+get().state.channels.find(c=>c.id===get().state.channelId).name
  function listEditor(){
    const p=panel(title(),t('Criar checklist','Create checklist'))
    const name=p.caption(t('Título ou mensagem','Title or message'))
    name.rows=1
    const group=el('div','','rich-items')
    const more=button(t('Adicionar item','Add item'),()=>line(true),'act')
    function line(focus){
      if(group.children.length===16)return
      const row=el('label','','rich-item')
      const field=el('input')
      const index=group.children.length+1
      field.maxLength=100
      field.placeholder=t('Escreva uma etapa','Describe a step')
      field.onkeydown=e=>{
        if(e.key==='Enter'&&!e.isComposing){
          e.preventDefault()
          if(row.nextElementSibling)row.nextElementSibling.querySelector('input').focus()
          else line(true)
        }
      }
      row.append(el('span','Item '+index),field)
      group.append(row)
      more.hidden=group.children.length===16
      if(focus)field.focus()
    }
    p.node.append(group,more)
    line(false);line(false)
    p.bar(t('Enviar lista','Send checklist'),async()=>{
      const values=[...group.querySelectorAll('input')].map(e=>e.value.trim()).filter(Boolean)
      if(!values.length||new Set(values).size!==values.length)throw Error(t('Inclua pelo menos um item e remova repetições.','Add at least one item and remove duplicates.'))
      await p.send(name.value.trim()||'Checklist',{checklist:values})
    })
    group.querySelector('input').focus()
  }
  function renderList(m){
    const box=el('div','','checklist'),head=el('div','','part-count')
    const part=m.part
    const progress=el('progress')
    progress.max=part.items.length
    progress.value=part.done.filter(Boolean).length
    progress.ariaLabel=t('Progresso','Progress')
    head.append(progress,el('span',progress.value+' / '+progress.max))
    box.append(head)
    part.items.forEach((s,index)=>{
      const label=el('label')
      const tick=el('input')
      tick.type='checkbox'
      tick.checked=part.done[index]
      tick.disabled=!writable()
      tick.onchange=async()=>{
        for(const x of box.querySelectorAll('input'))x.disabled=true
        try{
          const next=await api('chat/'+m.id,{action:'check',version:part.version,index,done:tick.checked})
          if(box.isConnected)box.replaceWith(renderList({...m,part:next}))
        }catch(e){
          tick.checked=part.done[index]
          for(const x of box.querySelectorAll('input'))x.disabled=!writable()
          showError(e.message)
        }
        await refresh().catch(e=>showError(e.message))
      }
      label.append(tick,literal('span',s))
      box.append(label)
    })
    return box
  }
  function field(q,index,saved){
    const box=el('fieldset','','rich-question')
    const key='q-'+index
    const legend=literal('legend',q.label)
    box.append(legend)
    const error=el('span','','field-error')
    error.id=key+'-error'
    box.setAttribute('aria-describedby',error.id)
    let read,details
    if(q.type==='text'){
      const input=el('input')
      input.maxLength=120
      input.autocomplete='off'
      input.value=saved||''
      input.translate=false
      input.ariaLabel=q.label
      const count=el('small')
      input.oninput=()=>{count.textContent=input.value.length+' / 120'}
      input.oninput()
      box.append(input,count)
      read=()=>input.value.trim()
    }else if(q.type==='select'){
      const select=el('select')
      select.ariaLabel=q.label
      select.translate=false
      select.append(new Option(t('Escolha uma opção','Choose an option'),''))
      for(const s of q.options)select.append(new Option(s,s))
      select.value=saved||''
      box.append(select)
      read=()=>select.value
    }else{
      const yes=q.type==='yesno'
      const choices=el('div','',yes?'rich-binary':'rich-choices')
      const values=yes?[true,false]:q.options
      const checks=values.map(value=>{
        const item=el('label')
        const input=el('input')
        input.type=yes?'radio':'checkbox'
        input.name=key
        input.checked=yes?saved===value:!!saved?.includes(value)
        item.append(input,literal('span',yes?(value?t('Sim','Yes'):t('Não','No')):value))
        choices.append(item)
        return input
      })
      read=()=>{
        const active=values.filter((_,i)=>checks[i].checked)
        return yes?active[0]:active
      }
      if(q.type==='multi'){
        details=el('details')
        const summary=literal('summary','')
        const update=()=>{summary.textContent=read().join(', ')||t('Escolha uma ou mais opções','Choose one or more options')}
        choices.onchange=update
        update()
        details.append(summary,choices)
        box.append(details)
      }else box.append(choices)
    }
    box.append(error)
    return {box,read,valid(){
      const value=read()
      const valid=typeof value==='boolean'||!!value?.length
      error.textContent=valid?'':t('Responda esta pergunta.','Please answer this question.')
      if(!valid&&details)details.open=true
      return valid
    }}
  }
  function ask(m){
    touched.add(m.id)
    const p=panel(m.author,t('Perguntas rápidas','Quick questions'))
    p.node.append(literal('strong',m.text,'ask-title'),el('p',t('Sua resposta ficará visível no canal. Não inclua senhas ou chaves.','Your reply will be visible in the channel. Keep passwords and keys private.'),'ask-hint'))
    const fields=m.part.fields.map((q,i)=>field(q,i,drafts.get(m.id)?.[i]))
    const answers=()=>fields.map(f=>f.read())
    p.node.append(...fields.map(f=>f.box))
    p.form.oninput=()=>{
      drafts.set(m.id,answers())
      for(const field of fields)if(field.box.querySelector('.field-error').textContent)field.valid()
    }
    p.cancel.textContent=t('Mais tarde','Later')
    p.bar(t('Enviar respostas','Send answers'),async()=>{
      const missing=fields.filter(f=>!f.valid())
      if(missing.length){missing[0].box.querySelector('input,select').focus();return}
      await api('chat/'+m.id,{action:'answer',answers:answers()})
      drafts.delete(m.id)
      p.close()
      await refresh()
      showToast(t('Respostas enviadas no fio.','Answers sent in the thread.'))
    })
    $('#detail-title').focus()
  }

  function decorate(box,m){
    const a=m.part
    if(!a)return
    if(a.kind==='checklist')box.append(renderList(m))
    if(a.kind==='questions'){
      const me=!a.closed&&a.to===get().state.name&&writable()
      const card=el('div','','questions-card')
      const status=a.closed?t('Encerrado','Closed'):a.answer?t('Respondido','Answered'):me?t('Responder','Answer'):t('Para ','For ')+a.to
      const count=a.fields.length
      card.append(icon(glyphs.ask),el('span',count===1?t('1 pergunta','1 question'):count+t(' perguntas',' questions')))
      if(a.answer||me)card.append(button(status,()=>a.answer?showContext(a.answer):ask(m),'part-button'))
      else card.append(literal('small',status))
      box.append(card)
    }
    const path='/api/media/'+get().project+'/'+m.id
    if(a.kind==='image'){
      const image=el('img')
      image.loading='lazy'
      image.src=path
      image.translate=false
      image.alt=m.text
      image.width=a.width
      image.height=a.height
      const open=button('',()=>{
        const p=panel(m.author,t('Imagem','Image'))
        dialog.classList.add('media-view')
        const large=el('img','','zoom-picture')
        large.translate=false
        large.alt=m.text
        large.src=path
        p.node.append(large,literal('p',m.text))
        const full=el('a',t('Abrir em tamanho original','Open full size'),'act')
        full.target='_blank'
        full.rel='noopener'
        full.href=path
        formBar(full)
      },'chat-image')
      open.ariaLabel=t('Ampliar imagem','Enlarge image')
      image.onerror=()=>open.replaceChildren(el('span',t('Imagem indisponível','Image unavailable')))
      open.append(image)
      box.append(open)
    }
    if(a.kind==='audio'){
      const audio=el('audio','','chat-audio')
      audio.controls=true
      audio.preload='none'
      audio.src=path
      audio.ariaLabel=t('Mensagem de voz','Voice message')
      box.append(audio)
      audio.onerror=()=>audio.replaceWith(el('p',t('Áudio indisponível','Audio unavailable')))
    }
  }
  function incoming(){
    if(!writable()||get().view!=='chat'||dialog.open||document.hidden||input.value||get().reply||!menu.hidden||'menu' in $('#shell').dataset)return
    const {state}=get()
    const found=state.messages.find(m=>m.part?.kind==='questions'&&!m.part.answer&&!m.part.closed&&m.part.to===state.name&&!touched.has(m.id)&&state.unread.messages.includes(m.id))
    if(found)ask(found)
  }
  document.addEventListener('visibilitychange',incoming)

  function encoded(blob){
    return new Promise((resolve,reject)=>{
      const reader=new FileReader()
      reader.onerror=()=>reject(Error(t('Falha ao ler o arquivo.','Unable to read file.')))
      reader.onload=()=>resolve(reader.result.split(',')[1])
      reader.readAsDataURL(blob)
    })
  }
  async function picture(file){
    if(!writable()||dialog.open)return
    if(!['image/png','image/jpeg','image/webp'].includes(file.type)||file.size>12*1024*1024){
      showError(t('Use uma imagem PNG, JPEG ou WebP de até 12 MB.','Choose a PNG, JPEG or WebP up to 12 MB.'))
      return
    }
    const p=panel(title(),t('Enviar imagem','Send image'))
    const status=el('p',t('Preparando imagem…','Preparing image…'))
    p.node.append(status)
    let bitmap
    try{
      bitmap=await createImageBitmap(file)
      const canvas=el('canvas')
      let side=1600,blob
      do{
        const scale=Math.min(1,side/Math.max(bitmap.width,bitmap.height))
        canvas.width=Math.max(1,Math.round(bitmap.width*scale))
        canvas.height=Math.max(1,Math.round(bitmap.height*scale))
        canvas.getContext('2d').drawImage(bitmap,0,0,canvas.width,canvas.height)
        blob=await new Promise(resolve=>canvas.toBlob(resolve,'image/png'))
        if(!blob)throw Error()
        side=Math.floor(side*.8)
      }while(blob.size>2400000&&side>400)
      if(!p.active())return
      const preview=el('img','','preview-picture')
      preview.src=URL.createObjectURL(blob)
      preview.alt=t('Prévia da imagem','Image preview')
      p.cleanup.push(()=>URL.revokeObjectURL(preview.src))
      status.replaceWith(preview)
      const caption=p.caption(t('Legenda opcional','Optional caption'))
      const data=await encoded(blob)
      if(!p.active())return
      p.bar(t('Enviar imagem','Send image'),()=>p.send(caption.value.trim()||t('Imagem','Image'),{media:{kind:'image',data}}))
      caption.focus()
    }catch{if(p.active())status.textContent=t('Não consegui abrir essa imagem. Escolha outro arquivo.','Could not open this image. Choose a different file.')}
    finally{bitmap?.close()}
  }

  let worker,serial=0,idle
  const jobs=new Map()
  function stopWorker(){
    worker?.terminate()
    worker=null
    for(const cb of jobs.values())cb({error:true})
    jobs.clear()
    clearTimeout(idle)
  }
  function transcribe(samples,lang){
    if(!worker){
      worker=new Worker('/voice/worker.mjs',{type:'module'})
      worker.onmessage=({data})=>{
        jobs.get(data.id)?.(data)
        jobs.delete(data.id)
        if(!jobs.size)idle=setTimeout(stopWorker,180000)
      }
      worker.onerror=stopWorker
    }
    clearTimeout(idle)
    const id=++serial
    return new Promise(resolve=>{
      const limit=setTimeout(stopWorker,120000)
      jobs.set(id,data=>{clearTimeout(limit);resolve(data)})
      worker.postMessage({samples,id,lang,project:get().project})
    })
  }
  window.addEventListener('pagehide',stopWorker)

  async function record(){
    if(!writable()||dialog.open)return
    const p=panel(title(),t('Mensagem de voz','Voice message'))
    const status=el('p',t('Permita o acesso ao microfone para gravar.','Allow microphone access to record.'),'voice-status')
    status.role='status'
    p.node.append(status)
    const hint=el('p',t('O reconhecimento acontece neste dispositivo. No primeiro uso, o modelo ocupa 32 MB.','Speech recognition runs on this device. The first use downloads a 32 MB model.'),'ask-hint')
    p.node.append(hint)
    const lang=document.documentElement.lang==='en'?'en':'pt'
    let stream,recorder,clock,limit
    const release=()=>{
      clearTimeout(limit)
      clearInterval(clock)
      stream?.getTracks().forEach(track=>track.stop())
    }
    const stop=()=>{
      if(recorder?.state==='recording')recorder.stop()
      release()
    }
    const onHide=()=>{if(document.hidden)stop()}
    p.cleanup.push(stop,()=>document.removeEventListener('visibilitychange',onHide))
    document.addEventListener('visibilitychange',onHide)
    if(!navigator.mediaDevices?.getUserMedia||!window.MediaRecorder){
      status.textContent=t('Gravação indisponível. Use um navegador com microfone em uma conexão segura.','Recording unavailable. Use a secure browser with microphone support.')
      return
    }
    const chunks=[]
    try{
      stream=await navigator.mediaDevices.getUserMedia({audio:{channelCount:1},video:false})
      if(!p.active()||document.hidden){release();p.close();return}
      recorder=new MediaRecorder(stream)
      recorder.ondataavailable=event=>{if(event.data.size)chunks.push(event.data)}
      recorder.onstop=()=>{
        release()
        if(!p.active())return
        const blob=new Blob(chunks,{type:recorder.mimeType})
        preview(blob).catch(()=>{
          if(p.active())status.textContent=t('Gravação inválida. Feche e tente gravar novamente.','Invalid recording. Close and record again.')
        })
      }
      recorder.onerror=()=>{release();status.textContent=t('Gravação interrompida.','Recording interrupted.')}
      recorder.start()
      const start=performance.now()
      const timer=el('strong','','voice-clock')
      const count=()=>{timer.textContent=Math.min(60,Math.floor((performance.now()-start)/1000))+' / 60 s'}
      count()
      status.replaceChildren(el('i','','record-dot'),t('Gravando','Recording'),timer)
      clock=setInterval(count,250)
      limit=setTimeout(stop,60000)
      const end=button(t('Parar gravação','Stop recording'),stop,'main')
      end.id='stopAudio'
      formBar(p.cancel,end)
      end.focus()
      // Warm the model only after the person has started a recording.
      try{transcribe(null,lang).catch(()=>{})}catch{}
    }catch{
      release()
      if(p.active())status.textContent=t('Sem acesso ao microfone. Confira a permissão do navegador e tente novamente.','No microphone access. Check the browser permission and try again.')
    }
    async function preview(blob){
      formBar(p.cancel)
      status.textContent=t('Preparando áudio…','Preparing audio…')
      const buffer=await new OfflineAudioContext(1,1,16000).decodeAudioData(await blob.arrayBuffer())
      const pcm=buffer.getChannelData(0).slice(0,16000*60)
      if(!p.active())return
      if(pcm.length<1600){status.textContent=t('Áudio curto demais. Grave novamente.','Recording too short. Record again.');return}
      const view=new DataView(new ArrayBuffer(pcm.length*2))
      for(let i=0;i<pcm.length;i++)view.setInt16(i*2,Math.round(Math.max(-1,Math.min(1,pcm[i]))*32767),true)
      const data=await encoded(new Blob([view.buffer]))
      if(!p.active())return
      const player=el('audio','','chat-audio')
      player.controls=true
      player.src=URL.createObjectURL(blob)
      player.ariaLabel=t('Ouvir gravação','Preview recording')
      p.cleanup.push(()=>{player.pause();URL.revokeObjectURL(player.src)})
      p.node.prepend(player)
      const field=p.caption(t('Texto que acompanha o áudio','Text sent with the audio'))
      const only=button(t('Usar só o texto','Use text only'),()=>{
        if(field.value.length>800){showError(t('Reduza para 800 caracteres.','Shorten to 800 characters.'));return}
        if(!field.value.trim()){field.focus();return}
        write(field.value.trim())
        p.close()
        input.focus()
      })
      p.bar(t('Enviar áudio','Send audio'),async()=>{
        if(field.value.length>800)throw Error(t('Reduza para 800 caracteres.','Shorten to 800 characters.'))
        await p.send(field.value.trim()||t('Mensagem de voz','Voice message'),{media:{kind:'audio',data}})
      },only)
      const language=el('select')
      language.append(new Option('Português','pt'),new Option('English','en'),new Option('Español','es'),new Option('Italiano','it'))
      language.value=lang
      const languageLabel=el('label',t('Idioma da gravação','Recording language'),'voice-lang')
      languageLabel.append(language)
      p.node.insertBefore(languageLabel,hint)
      hint.textContent=t('Revise o texto antes de enviar. O áudio só é compartilhado ao tocar em Enviar áudio.','Review before sending. Only Send audio shares your recording.')
      let last='',turn=0
      const initial=field.value
      async function recognize(){
        const request=++turn
        status.textContent=t('Transcrevendo neste dispositivo…','Transcribing on this device…')
        let result
        try{result=await transcribe(pcm,language.value)}catch{result={error:true}}
        if(!p.active()||request!==turn)return
        if(!result.text){
          status.textContent=result.error?t('Transcrição indisponível. Você pode digitar ou enviar o áudio.','Transcription unavailable. Type or send audio.'):t('Nenhuma fala detectada. Você pode digitar ou enviar o áudio.','No speech detected. Type or send audio.')
          return
        }
        const text=[initial.trim(),result.text].filter(Boolean).join(' ')
        if(field.value===initial||field.value===last){
          field.value=last=text
          field.oninput()
          status.textContent=t('Transcrição pronta para revisão.','Transcript ready for review.')
        }else{
          status.replaceChildren(literal('span',result.text),button(t('Usar transcrição','Use transcript'),()=>{
            field.value=last=text
            field.oninput()
            status.textContent=''
          }))
        }
      }
      language.onchange=recognize
      await recognize()
    }
  }
  return {decorate,incoming,hide,clear:shut}
}
