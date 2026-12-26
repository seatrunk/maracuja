# Atualizações automáticas na VPS

Para a instalação padrão do Maracujá com uma conta criada, Ubuntu 24.04 x86_64 e systemd. O timer consulta a `main` do repositório privado `seatrunk/maracuja` a cada cinco minutos. A primeira consulta ocorre cerca de 30 segundos após a ativação. Não há porta nova, alteração do Caddy ou dependência do GitHub Actions.

## Ativar uma vez

Na VPS, use a raiz do projeto ou a pasta extraída do pacote do atualizador.

```sh
sudo apt-get update
sudo apt-get install -y git openssh-client ca-certificates curl build-essential
sudo python3 -I deploy/auto_update.py install
```

Copie a linha pública `ssh-ed25519 ... maracuja-vps` para [Deploy keys do Maracujá](https://github.com/seatrunk/maracuja/settings/keys/new). Use o título `maracuja-vps`, deixe **Allow write access** desmarcado e salve. Volte ao terminal e pressione Enter. O instalador verifica a leitura antes de habilitar o timer. Se repetir a instalação, ele reutiliza a chave existente. A chave privada fica em `/etc/maracuja/update_ed25519`.

É necessário acesso de saída a github.com pela porta SSH 22 e a Rust e crates.io via HTTPS. A chave pública do host GitHub está fixada no instalador. Em caso de rotação, confirme a [chave oficial](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints) antes de atualizar o instalador.

## Publicar uma versão

Proteja a main e revise os merges. Quem altera o código e eleva a versão pode publicar um binário com acesso aos dados e credenciais do aplicativo. Mantenha migrações compatíveis com o executável anterior. Para uma mudança incompatível, pause o timer e planeje uma manutenção manual.

1. Aumente a versão estável no formato X.Y.Z em Cargo.toml, atualize Cargo.lock e faça os testes. Inclua o código e os dois arquivos no mesmo merge. O atualizador ignora prévias, versões iguais e inferiores. Versões antigas sem campo de versão são tratadas como 0.3.0.
2. A VPS baixa o código, prepara o Rust estável mínimo no primeiro uso e baixa as dependências com o lockfile. Os processos temporários de build rodam com usuário separado, dois jobs, limite de 2 GiB e 150% de CPU. A compilação limpa, os testes Rust e os testes locais de API rodam sem rede externa. O cache do Rust fica em `/var/cache/maracuja-build`.
3. Se a main ou a configuração mudar durante o build, a troca fica para a próxima verificação. Se o build falhar, o mesmo commit pode ser tentado novamente uma hora após o início da tentativa.
4. Só o Maracujá é parado para copiar os dados, trocar o binário e reiniciar. Pode haver uma breve indisponibilidade e interrupção de tarefas em andamento. O teste local exige a nova versão e uma conta já cadastrada. Atualize a aba do navegador após a troca.
5. Se a ativação falhar, o atualizador tenta restaurar o executável anterior e bloqueia aquele commit. O banco em uso é preservado para evitar apagar escritas recentes. Após uma ativação bem-sucedida ficam os três backups mais recentes em `/var/lib/maracuja-updater/backups`, com o executável, a configuração privada e a pasta de dados, incluindo arquivos SQLite auxiliares. Mantenha também backups externos protegidos.

O atualizador privilegiado e suas unidades só mudam quando se executa o instalador manualmente. Para revisar o comportamento sem acesso à produção, rode `python3 -I tests/updater.py` após `cargo build --release --locked`. O teste usa processos reais com dados temporários e simula o controle de serviços.

## Operação

```sh
systemctl list-timers maracuja-update.timer
sudo journalctl -u maracuja-update.service -n 60 --no-pager
curl -fsS https://maracuja.margalho.xyz/api/session
```

Para pausar as próximas verificações, use `sudo systemctl disable --now maracuja-update.timer`. Aguarde eventual atualização em andamento terminar. Para reativar, use `sudo systemctl enable --now maracuja-update.timer`.

Se a reversão automática não recuperar o serviço, pause o timer, consulte também `sudo journalctl -u maracuja.service` e preserve os dados atuais antes de recuperar uma cópia. Após diagnosticar e corrigir o motivo de uma falha, é possível liberar uma nova tentativa manual do mesmo commit com o serviço saudável e o atualizador parado.

```sh
sudo rm -f /var/lib/maracuja-updater/failed /var/lib/maracuja-updater/build-attempt
sudo systemctl start --no-block maracuja-update.service
sudo journalctl -fu maracuja-update.service
```
