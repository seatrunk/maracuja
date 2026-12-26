# Maracujá em uma VPS com Caddy

O processo escuta em 127.0.0.1:8713. O Caddy recebe HTTPS e encaminha o pedido ao Maracujá. O registro DNS deve apontar para a VPS. O Cloudflare Tunnel é opcional e não é instalado por este pacote.

## Antes de instalar

O instalador atende a uma **primeira instalação** em Linux com systemd e Caddy 2 no próprio host. Confira a arquitetura com `uname -m`, a distribuição em `/etc/os-release` e o uso do Caddyfile com `systemctl cat caddy`. O pacote binário é para x86_64 com glibc 2.34 ou posterior. Em outra arquitetura, compile a partir do repositório na VPS com Rust estável e `cargo build --release --locked`.

Confira a grafia e a delegação do domínio no registrador. Verifique se a zona está ativa na Cloudflare e se o registro de maracuja aponta para a VPS correta. Com proxy ativo, o DNS público pode mostrar os endereços da Cloudflare. Confira também o destino de eventuais registros AAAA. Use HTTPS até o Caddy com certificado válido e Full (strict) para o hostname. Não altere a política de toda a zona sem avaliar o impacto sobre a outra API. Não aplique Cache Everything ao aplicativo.

A porta 8713 deve estar livre e ficar privada. O Caddy precisa receber o tráfego web e conseguir emitir um certificado para o novo domínio. Para uma equipe fechada, configure também uma política restritiva de acesso na borda e proteja o acesso direto à origem. As contas do Maracujá compartilham o mesmo canal e quadro.

O script verifica se o Caddy usa `/etc/caddy/Caddyfile` na inicialização e na recarga. Confirme que o arquivo reflete a configuração ativa, sem alterações pendentes ou imports que já incluam o subdomínio. Uma recarga aplica todo o arquivo. Se o Caddy roda em Docker, a interface local do contêiner não é a interface do host. Nesse caso, não execute este instalador.

## Primeira publicação

Na pasta extraída, ou na raiz do repositório depois de compilar, execute:

```sh
sudo bash deploy/install.sh maracuja.margalho.xyz
```

O script valida uma cópia do Caddyfile com o bloco novo, salva o original em `/etc/maracuja/Caddyfile.before`, instala o executável em `/opt/maracuja` e ativa o serviço com limite de 256 MiB. O banco começa vazio em `/var/lib/maracuja`. O script testa a ativação restrita em loopback, compara o arquivo original, aplica a nova versão e recarrega o Caddy. Se a recarga falhar, tenta voltar à cópia anterior e desativa o novo serviço. Não apaga o banco. Uma falha posterior de DNS ou de emissão de certificado exige verificação separada.

Teste o site e confira se a API anterior continua a responder. Se houver Cloudflare Access, faça a verificação no navegador autenticado.

```sh
curl -fsS https://maracuja.margalho.xyz/api/session
sudo systemctl status maracuja --no-pager
sudo journalctl -u maracuja -n 30 --no-pager
```

Em uma instalação vazia, a resposta deve indicar `"setup":true`. Abra o site por HTTPS e obtenha o código apenas em um terminal privado:

```sh
sudo sed -n 's/^MARACUJA_SETUP_CODE=//p' /etc/maracuja/server.env
```

O código é exigido para criar a primeira conta. Não o cole em mensagens nem o salve no repositório. Depois da ativação, use convites individuais. O código de instalação não concede novas contas. O serviço exige a variável a cada início.

## Configuração manual

A unidade está em `deploy/maracuja.service`. Em uma instalação personalizada, mantenha o endereço de loopback, a pasta de dados persistente e um arquivo de ambiente legível apenas pelo administrador. Defina `MARACUJA_PUBLIC_ORIGIN` como a origem HTTPS exata sem barra no fim. Gere `MARACUJA_SETUP_CODE` com `openssl rand -hex 32`. O modo público aceita o Host configurado e requer X-Forwarded-Proto igual a https. Escritas exigem Origin coincidente. O limite de entrada é compartilhado, 30 tentativas por minuto. Configure provedores opcionais conforme [Integrações](integrations.md).

Use o bloco de `deploy/Caddyfile.maracuja` em nível superior, fora do bloco da outra API. Não reescreva Host ou Origin. Valide a configuração completa antes de recarregar.

## Reversão

Remova somente o novo bloco do Caddyfile e preserve mudanças feitas depois. Compare com o backup. Rode `sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` e, se passar, `sudo systemctl reload caddy`. Verifique a outra API e execute `sudo systemctl disable --now maracuja`. O banco fica preservado. Antes de atualizar a versão, pare o serviço e faça uma cópia íntegra da pasta de dados, incluindo arquivos WAL.

## Teste de integração local

Com o build de produção, Caddy e OpenSSL disponíveis, use `python3 tests/caddy.py`. O teste cria um certificado efêmero e dois hosts locais. Não acessa a zona DNS nem a VPS.
