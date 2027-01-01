// Local recognition with TinyASR and Silero VAD. Notices at /voice/licenses.txt.
let runtime
const decoder = new TextDecoder()
async function unpack(response) {
  if (!response.ok) throw new Error('model')
  return new Uint8Array(await new Response(response.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer())
}
// Cache only a pinned, public model. Never persist audio or transcripts.
async function languagePack(project){
  const hash='7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20'
  let cache
  try {cache=await caches.open('maracuja-voice-v1')}catch{}
  const key='/voice/pack-'+hash
  async function verified(response){
    if (!response?.ok)return
    const bytes=await response.arrayBuffer()
    if(bytes.byteLength!==32201841)return
    const digest=new Uint8Array(await crypto.subtle.digest('SHA-256',bytes))
    if([...digest].map(n=>n.toString(16).padStart(2,'0')).join('')===hash)return bytes
  }
  if(cache){
    try{
      const data=await verified(await cache.match(key))
      if(data)return unpack(new Response(data))
    }catch{}
  }
  const bytes=await verified(await fetch('/api/voice/model',{method:'POST',headers:{'X-Maracuja-Project':String(project)}}))
  if (!bytes)throw new Error('model')
  if(cache)cache.put(key,new Response(bytes)).catch(()=>{})
  return unpack(new Response(bytes))
}
async function load(project) {
  const [wasm, model, detector] = await Promise.all([
    fetch('/voice/engine.wasm').then(r=>r.arrayBuffer()),
    languagePack(project),
    fetch('/voice/detector.gz').then(unpack)
  ])
  const {instance} = await WebAssembly.instantiate(wasm, {env:{now:()=>performance.now()/1000}})
  const x = instance.exports
  function bytes(data) {
    const ptr=x.tinyasr_alloc(data.byteLength)
    new Uint8Array(x.memory.buffer,ptr,data.byteLength).set(new Uint8Array(data.buffer,data.byteOffset,data.byteLength))
    return ptr
  }
  function string(ptr) {
    const mem=new Uint8Array(x.memory.buffer)
    return decoder.decode(mem.subarray(ptr,mem.indexOf(0,ptr)))
  }
  const error=x.tinyasr_alloc(256), m=bytes(model), d=bytes(detector)
  const handle=x.tinyasr_load(m,model.length,d,detector.length,error,256)
  x.tinyasr_dealloc(m,model.length)
  x.tinyasr_dealloc(d,detector.length)
  if (!handle) throw new Error('load')
  return (samples,lang)=>{
    const code=new TextEncoder().encode(lang+'\0')
    const p=bytes(code)
    const file=x.tinyasr_file_new(handle,p,4,error,256)
    x.tinyasr_dealloc(p,code.length)
    if (!file) throw new Error('language')
    const words=[]
    function collect() {
      for(let ptr;(ptr=x.tinyasr_file_next(file));) {
        for(const word of JSON.parse(string(ptr))) words.push(word.text)
      }
    }
    try {
      for(let start=0;start<samples.length;start+=80000) {
        const part=samples.subarray(start,start+80000)
        const pcm=bytes(part)
        x.tinyasr_file_push(file,pcm,part.length)
        x.tinyasr_dealloc(pcm,part.byteLength)
        collect()
      }
      x.tinyasr_file_finish(file)
      collect()
      return words.join(' ').trim()
    } finally { x.tinyasr_file_free(file) }
  }
}
self.onmessage=async({data:{samples,lang,id,project}})=>{
  try {
    runtime??=load(project)
    const transcribe=await runtime
    self.postMessage({id,text:samples?transcribe(samples,lang):''})
  } catch {
    runtime=undefined
    self.postMessage({id,error:true})
  }
}
