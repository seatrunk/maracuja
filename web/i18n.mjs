// Only the selected language needs a dictionary. Keep the original text so a
// language change never reloads a conversation or discards a form or draft.
export let lang='pt'
let lookup,request=0
export const translateStr=s=>s&&lookup?lookup(s):s
export function localize(pt,en){
  if(lang==='en')return en
  return Array.isArray(pt)?pt.map(translateStr):translateStr(pt)
}
export const confirmAction=text=>window.confirm(translateStr(text))

const saved=new WeakMap()
const skip='pre,code,script,style,textarea,.langBtn,.teamName,.byline,.pill,.cardTitle,.uCardName b,.projMenu .grow,'+
  '#who,#currentProject,#suggestions,#areaOptions,.history q,[translate=no]'
const attrs=['placeholder','title','aria-label','alt']
const attrSelector=attrs.map(name=>'['+name+']').join(',')
function translateValue(node){
  const value=node.nodeValue
  if(!value)return
  const previous=saved.get(node)
  const source=previous?.translated===value?previous.source:value
  const translated=translateStr(source)
  if(translated!==source)saved.set(node,{source,translated})
  else saved.delete(node)
  if(translated!==value)node.nodeValue=translated
}
function translateText(node){
  if(node.nodeValue.trim()&&!node.parentElement?.closest(skip))translateValue(node)
}
function translateAttrs(element){
  if(element.matches('.langBtn,.teamLine,.msg,[translate=no]'))return
  for(const name of attrs){
    const attr=element.getAttributeNode(name)
    if(attr)translateValue(attr)
  }
}
export function translateTree(root){
  if(!root)return
  if(root.nodeType===Node.TEXT_NODE)return translateText(root)
  if(root.nodeType!==Node.ELEMENT_NODE)return
  const walk=document.createTreeWalker(root,NodeFilter.SHOW_TEXT)
  let node
  while((node=walk.nextNode()))translateText(node)
  if(root.matches(attrSelector))translateAttrs(root)
  for(const element of root.querySelectorAll(attrSelector))translateAttrs(element)
}

const buttons=document.querySelectorAll('.langBtn')
async function choose(next){
  const id=++request
  let dictionary
  try{
    if(next==='zh')dictionary=await import('./zh.mjs')
    if(next==='en')dictionary=await import('./en.mjs')
  }catch{return}
  if(id!==request)return
  lookup=dictionary?.translate
  lang=next
  document.documentElement.lang={pt:'pt-BR',en:'en',zh:'zh-CN'}[lang]
  for(const b of buttons)b.ariaPressed=String(b.dataset.lang===lang)
  translateTree(document.body)
  translateTree(document.querySelector('title'))
  window.dispatchEvent(new Event('maracuja-language'))
  try{localStorage.setItem('maracuja_lang',lang)}catch{}
}
for(const button of buttons)button.onclick=()=>choose(button.dataset.lang)
let preferred
try{preferred=localStorage.getItem('maracuja_lang')}catch{}
const requested=new URLSearchParams(location.search).get('lang')
if(['pt','en','zh'].includes(requested))await choose(requested)
else if(preferred==='zh'||preferred==='en')await choose(preferred)

new MutationObserver(mutations=>{
  if(lang==='pt')return
  for(const m of mutations){
    if(!m.target.isConnected)continue
    if(m.type==='attributes')translateAttrs(m.target)
    else if(m.type==='characterData')translateText(m.target)
    else for(const child of m.addedNodes)if(child.isConnected)translateTree(child)
  }
}).observe(document.body,{childList:true,subtree:true,characterData:true,attributes:true,attributeFilter:attrs})
