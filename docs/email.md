# Convites por e-mail na VPS

A configuração vale para todos os projetos desta instalação. Sem credencial, remetente válido e origem pública HTTPS, o Maracujá mantém os convites por link e código.

## Configuração única no Ubuntu 24.04

Verifique o domínio de envio no [Resend](https://resend.com/domains). Crie uma chave de envio restrita ao domínio e desative o rastreamento de cliques para manter os links de uso único fora de redirecionamentos. Use um endereço do domínio verificado como remetente. Ele pode ser diferente do domínio do aplicativo.

Com a versão 1.7.0 ou superior na instalação padrão, execute o bloco abaixo na VPS em uma sessão SSH interativa. Ele pede o endereço e a chave, grava a credencial criptografada para a máquina e reinicia apenas o Maracujá. Esse reinício desconecta sessões em tempo real brevemente e pode interromper trabalhos. Escolha um momento sem tarefas em execução.

```bash
sudo bash -eu -o pipefail -c '
read -rp "Remetente verificado (somente o endereço): " from </dev/tty
[[ "$from" =~ ^[a-zA-Z0-9._+-]+@[a-zA-Z0-9.-]+[.][a-zA-Z]{2,}$ ]] || exit 1
umask 077
dir=/etc/systemd/system/maracuja.service.d
mkdir -p "$dir"
systemd-ask-password "Chave de envio do Resend" |
  systemd-creds encrypt --with-key=host --name=resend.key - /etc/maracuja/resend.cred
printf "[Service]\\nLoadCredentialEncrypted=resend.key:/etc/maracuja/resend.cred\\nEnvironment=MARACUJA_MAIL_FROM=%s\\n" "$from" > "$dir/mail.conf"
systemctl daemon-reload
systemctl restart maracuja.service
systemctl is-active maracuja.service
'
```

Recarregue a página como administrador. Em **Acessos → Convidar**, teste com um endereço seu. O aviso de envio indica aceite pelo serviço. Confira a caixa de entrada para validar a entrega. A chave fica fora do banco e do arquivo server.env. O systemd fornece ao processo o arquivo de credencial `resend.key` no diretório `CREDENTIALS_DIRECTORY`.

Para trocar a chave, execute o mesmo bloco e revogue a chave antiga após confirmar a nova. Ao migrar a VPS, gere outra credencial na máquina de destino. Para desativar o envio, remova apenas o arquivo `/etc/systemd/system/maracuja.service.d/mail.conf`, execute `sudo systemctl daemon-reload` e `sudo systemctl restart maracuja.service`. Revogue também a chave no provedor.

## Privacidade

O envio usa o endereço do destinatário, o nome do projeto, o login de quem convidou e o link de uso único. O destinatário fica visível aos administradores enquanto o convite está pendente. O acesso depende da posse do link. Uma pessoa que receber o link encaminhado também poderá usá-lo. Em caso de envio incorreto, cancele o convite em **Acessos**.
