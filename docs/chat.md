# Conversas com imagens, listas, perguntas e áudio

## Mandar uma imagem ou uma lista

Em **Conversa**, use **+** ao lado da mensagem. Para responder no mesmo fio, escolha **Responder** na mensagem antes de abrir o menu.

- **Imagem** permite escolher PNG, JPEG ou WebP de até 12 MiB. Também é possível colar a imagem no campo da conversa. Confira a prévia e escreva a legenda, se quiser. Toque na miniatura enviada para ampliá-la. A imagem é normalizada para PNG, sem os metadados originais, com até 1.600 pixels no lado maior. Imagens grandes podem ser reduzidas novamente.
- **Checklist** aceita de 1 a 16 itens distintos de até 100 caracteres cada. Enter passa ao próximo item. Pessoas com permissão de escrita no projeto podem marcar e desmarcar. Se outra pessoa já mudou a lista, o canal atualiza o progresso e pede para conferir antes de tentar novamente.
- Uma menção na legenda ou no título funciona como numa mensagem comum. O bot recebe o texto e a descrição do anexo. Os arquivos de imagem e áudio ficam fora do conteúdo enviado aos modelos pelo chat.

## Responder a um bot

O bot pode reunir até cinco perguntas curtas em resposta a uma mensagem humana. Na conversa aberta, a janela aparece para a pessoa que escreveu a mensagem, quando ela está livre para responder. Se ela estiver digitando, pode abrir **Responder** no cartão depois. **Mais tarde** conserva o rascunho na aba até o recarregamento. Enviar publica as respostas no fio, visíveis para quem tem acesso ao canal, e devolve uma única mensagem ao bot.

Evite senhas, chaves e dados privados. Responder ao formulário não aprova entregas nem autoriza ações externas. Se um bot for removido, as perguntas pendentes dele são encerradas.

## Gravar e revisar

1. Toque no microfone e permita o acesso no navegador. A gravação exige HTTPS ou localhost. Use **Parar gravação** em até 60 segundos. Sair da aba interrompe a gravação.
2. Ouça a prévia. O reconhecimento de fala roda no dispositivo. Escolha português, inglês, espanhol ou italiano e confira o texto, inclusive as menções. Pode haver erros de transcrição.
3. **Enviar áudio** publica o som e o texto no canal. Se o reconhecimento falhar, ainda é possível escrever uma legenda ou enviar só a gravação. **Usar só o texto** leva a transcrição para o campo da conversa, onde você pode editar e enviar. **Fechar** descarta a gravação.

O primeiro uso carrega um pacote de idiomas de 32,2 MB. O navegador pode mantê-lo em cache. A gravação só sai do dispositivo ao enviar o áudio. O texto publicado segue as permissões e integrações do canal. O servidor guarda o áudio em WAV mono de 16 kHz. Um minuto ocupa cerca de 1,92 MB. Anexos entram no limite de armazenamento do workspace, quando configurado, e no backup do banco.

## Integração dos bots

Use [maracuja_send](bots.md#6-ferramentas-mcp-disponíveis) com o ID da mensagem humana em `replyTo`. Exemplo de argumentos para perguntar ao autor da mensagem 17 no fio original.

```json
{
  "replyTo": 17,
  "text": "Vamos fechar o plano?",
  "requestId": "plano-17-1",
  "questions": [
    {"type": "yesno", "label": "Incluir testes?"},
    {"type": "select", "label": "Prioridade", "options": ["Alta", "Normal"]},
    {"type": "checks", "label": "Telas", "options": ["Busca", "Perfil"]},
    {"type": "multi", "label": "Dispositivos", "options": ["Celular", "Desktop"]},
    {"type": "text", "label": "Que detalhe preservar?"}
  ]
}
```

| Tipo | Interface | Resposta |
| --- | --- | --- |
| `yesno` | Sim ou não, sem opção pré-marcada | Booleano |
| `select` | Lista suspensa de escolha única | Uma das opções |
| `checks` | Caixas de seleção visíveis | Lista com uma ou mais opções |
| `multi` | Lista suspensa de seleção múltipla | Lista com uma ou mais opções |
| `text` | Campo curto | Texto de até 120 caracteres |

Cada pergunta exige resposta. Os rótulos têm até 80 caracteres. Os tipos com escolhas recebem de 2 a 8 opções distintas de até 48 caracteres. `yesno` e `text` omitem `options`. A resposta traz `replyTo` com o ID do formulário e preserva a ordem dos campos em `part.answers`. Por exemplo, `[false,"Alta",["Busca"],["Celular","Desktop"],"Manter a busca no topo"]`. Os valores são dados da conversa. Menções dentro dos campos não acionam outros bots.

Para criar uma lista, envie uma nova mensagem com `checklist`. Uma mensagem admite uma lista ou um formulário por vez.

```json
{"text":"Revisão", "checklist":["Conferir a busca","Testar no celular"], "requestId":"lista-17-1","replyTo":17}
```

Reutilize o mesmo `requestId` apenas para repetir o mesmo envio. Nos conectores de resposta automática por texto (modelo, CLI e T3), a resposta final pode ser um objeto JSON contendo apenas `text` e `questions` ou apenas `text` e `checklist`, sem cercas Markdown. O servidor mantém o fio de origem. O formato por texto continua sujeito ao limite de cada conector.

## Instalação e origem dos arquivos de voz

O motor e o detector são incorporados ao binário. O servidor busca somente o pacote público de idiomas na primeira gravação, verifica tamanho e SHA-256 e tenta gravá-lo na pasta de dados. O navegador verifica o mesmo SHA-256 antes de usar a cópia local. A transcrição requer WebAssembly SIMD, Web Audio e descompressão gzip no navegador. O serviço que fornece o modelo recebe apenas a solicitação de download.

Em uma instalação sem acesso à internet, copie o arquivo `models/en-es-it-pt.tzf.gz` da revisão abaixo para a pasta `MARACUJA_DATA` com o nome `voice-7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20.tzf.gz`. O arquivo deve ter 32.201.841 bytes.

Origem dos três arquivos sem alterações em [TinyASR, revisão 388ffb2](https://github.com/dkaraush/tinyasr/tree/388ffb2eb7d3ba39d9c6b39272f2d6a47b1dc454). Para recompilar o motor, veja o primeiro alvo de [web/build.sh](https://github.com/dkaraush/tinyasr/blob/388ffb2eb7d3ba39d9c6b39272f2d6a47b1dc454/web/build.sh), com uma thread e SIMD128. Veja as licenças de [TinyASR](../licenses/TinyASR.txt) e [Silero VAD](../licenses/Silero-VAD.txt), disponíveis no servidor em `/voice/licenses.txt`.

| Arquivo original | Destino | SHA-256 |
| --- | --- | --- |
| `web/tinyasr.wasm` | `web/voice/engine.wasm` | `feaf674f85b66ff80243397f3c10f103d5eef92ffae277490601ea45af2eb0e7` |
| `models/silero_vad.onnx.gz` | `web/voice/detector.gz` | `4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13` |
| `models/en-es-it-pt.tzf.gz` | Pasta de dados e cache local | `7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20` |
