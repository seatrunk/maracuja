# Atualizações automáticas na VPS

Para a instalação padrão do Maracujá com uma conta criada, Ubuntu 24.04 x86_64 e systemd. O timer consulta a `main` do repositório público `seatrunk/maracuja` por HTTPS anônimo a cada cinco minutos. A primeira consulta ocorre cerca de 30 segundos após a ativação. Não há porta nova, alteração do Caddy ou dependência do GitHub Actions.

## Ativar uma vez

Na VPS, use a raiz do projeto ou a pasta extraída do pacote do atualizador.

```sh
sudo apt-get update
sudo apt-get install -y git ca-certificates curl build-essential
sudo python3 -I deploy/auto_update.py install
```

O instalador testa a leitura e o download da `main` em um diretório temporário antes de ativar o timer. O servidor precisa de saída HTTPS para o GitHub, Rust e crates.io. A consulta Git não usa SSH, tokens, credenciais do usuário nem redirecionamentos HTTP. Se o repositório deixar de ser público, a consulta falha sem tentar outro meio de autenticação.

### Migrar uma instalação com chave de leitura

O atualizador é instalado separadamente. Faça uma cópia protegida de `/opt/maracuja/auto_update.py` e confira a versão da aplicação e a da `main` antes de reinstalar. Com o timer ativo, uma versão estável superior pode ser publicada automaticamente. Se houver versão pendente, siga o procedimento de manutenção antes de prosseguir.

1. Execute o instalador acima a partir do código revisado. Se o timer estava pausado, lembre que o instalador o habilita.
2. Execute `sudo python3 -I /opt/maracuja/auto_update.py probe`. O teste lê a referência, baixa o código em cache temporário e informa commit e versão. Ele não compila nem troca o aplicativo. Confira também um ciclo normal nos logs do serviço.
3. Compare a impressão de `sudo ssh-keygen -lf /etc/maracuja/update_ed25519.pub` com a chave de leitura nas configurações de deploy do repositório. Só depois de confirmar a correspondência e o funcionamento por HTTPS, revogue a chave exclusiva do atualizador e retire o par antigo e o arquivo dedicado `/var/lib/maracuja-updater/known_hosts`. Preserve as chaves de acesso à VPS.

Antes da revogação, é possível restaurar a cópia protegida do atualizador. Depois dela, use uma versão revisada com HTTPS. O transporte com validação TLS não substitui a revisão de código nem autentica uma assinatura de release.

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
curl -fsS https://maracuja.example.com/api/session
```

Para pausar as próximas verificações, use `sudo systemctl disable --now maracuja-update.timer`. Aguarde eventual atualização em andamento terminar. Para reativar, use `sudo systemctl enable --now maracuja-update.timer`.

Se a reversão automática não recuperar o serviço, pause o timer, consulte também `sudo journalctl -u maracuja.service` e preserve os dados atuais antes de recuperar uma cópia. Após diagnosticar e corrigir o motivo de uma falha, é possível liberar uma nova tentativa manual do mesmo commit com o serviço saudável e o atualizador parado.

```sh
sudo rm -f /var/lib/maracuja-updater/failed /var/lib/maracuja-updater/build-attempt
sudo systemctl start --no-block maracuja-update.service
sudo journalctl -fu maracuja-update.service
```
