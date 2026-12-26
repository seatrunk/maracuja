#!/usr/bin/env bash
# First install only. Run as root from the unpacked release or a release build.
set -Eeuo pipefail
umask 077
fail() { printf '%s\n' "$*" >&2; exit 1; }
[[ $EUID == 0 ]] || fail 'Use sudo bash deploy/install.sh'
root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$root"
read -r default_domain _ < deploy/Caddyfile.maracuja
domain=${1:-$default_domain}
[[ $domain =~ ^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$ ]] || fail 'Domínio inválido.'
for tool in caddy systemctl openssl curl cmp flock systemd-analyze; do
    command -v "$tool" >/dev/null || fail "Comando ausente: $tool"
done
exec 9>/run/maracuja-install.lock
flock -n 9 || fail 'Já existe uma instalação em andamento.'
bin=target/release/maracuja
if [[ -f SHA256SUMS ]]; then
    [[ $(uname -m) == x86_64 ]] || fail 'Este pacote requer Linux x86_64.'
    libc=$(getconf GNU_LIBC_VERSION) || fail 'Este pacote requer glibc 2.34 ou posterior.'
    [[ $libc =~ ^glibc[[:space:]]+([0-9]+)\.([0-9]+)$ ]] && ((BASH_REMATCH[1] > 2 || (BASH_REMATCH[1] == 2 && BASH_REMATCH[2] >= 34))) || fail 'Este pacote requer glibc 2.34 ou posterior.'
    sha256sum -c SHA256SUMS
    bin=maracuja
fi
[[ -x $bin ]] || fail 'Compile com cargo build --locked --release ou use o pacote da VPS.'
cfg=/etc/caddy/Caddyfile
unit=/etc/systemd/system/maracuja.service
etc=/etc/maracuja
[[ -f $cfg && ! -L $cfg ]] || fail 'Esperado /etc/caddy/Caddyfile regular. Consulte o guia para instalação manual.'
systemctl is-active --quiet caddy || fail 'Caddy precisa estar ativo via systemd.'
for op in ExecStart ExecReload; do
    systemctl show caddy -p "$op" --value | grep -F -- "$cfg" >/dev/null || fail "Confira $op do Caddy. Nenhuma configuração alterada."
done
for file in "$etc" "$unit" /opt/maracuja /var/lib/maracuja; do
    [[ ! -e $file && ! -L $file ]] || fail "Já existe $file. Instalação interrompida para preservar os arquivos."
done
if systemctl cat maracuja.service >/dev/null 2>&1; then fail 'Serviço já existente.'; fi
if grep -Fiq "$domain" "$cfg"; then fail 'Domínio já citado no Caddyfile. Confira antes de prosseguir.'; fi
if (echo >/dev/tcp/127.0.0.1/8713) 2>/dev/null; then fail 'A porta 8713 já está ocupada.'; fi

original=$(mktemp /etc/caddy/.maracuja-original.XXXXXXXX)
candidate=$(mktemp /etc/caddy/.maracuja-next.XXXXXXXX)
changed=0
installed=0
reload_attempted=0
finish() {
    result=$?
    trap - EXIT
    set +e
    if ((result != 0)); then
        if ((changed)); then
            if cmp -s "$cfg" "$etc/Caddyfile.installed"; then
                mv -f "$original" "$cfg"
                if ((reload_attempted)); then systemctl reload caddy; fi
            else
                printf '%s\n' 'Caddyfile mudou durante a operação. Confira o backup em /etc/maracuja/Caddyfile.before.' >&2
            fi
        fi
        if ((installed)); then
            systemctl disable --now maracuja.service
            printf '%s\n' 'O serviço foi desativado. Dados e configuração foram preservados. Consulte journalctl -u maracuja.' >&2
        fi
    fi
    rm -f "$original" "$candidate"
    exit "$result"
}
trap finish EXIT
cp -p "$cfg" "$original"
cp -p "$cfg" "$candidate"
printf '\n' >>"$candidate"
sed "1s/^[^[:space:]]*/$domain/" deploy/Caddyfile.maracuja >>"$candidate"
caddy validate --config "$candidate" --adapter caddyfile

install -d -m 0700 "$etc"
install -m 0600 "$original" "$etc/Caddyfile.before"
install -m 0600 "$candidate" "$etc/Caddyfile.installed"
{
    printf 'MARACUJA_PUBLIC_ORIGIN=https://%s\n' "$domain"
    printf 'PORT=8713\n'
    printf 'MARACUJA_SETUP_CODE=%s\n' "$(openssl rand -hex 32)"
} >"$etc/server.env"
install -d -m 0755 /opt/maracuja
install -m 0755 "$bin" /opt/maracuja/maracuja
install -m 0644 deploy/maracuja.service "$unit"
systemd-analyze verify "$unit"
systemctl daemon-reload
installed=1
systemctl enable --now maracuja.service
health=$(curl --noproxy '*' --retry 5 --retry-connrefused --retry-delay 1 --max-time 4 -fsS \
    -H "Host: $domain" -H 'X-Forwarded-Proto: https' http://127.0.0.1:8713/api/session)
[[ $health == *'"setup":true'* ]] || fail 'A aplicação não confirmou o modo de ativação protegida.'
cmp -s "$original" "$cfg" || fail 'Caddyfile alterado durante a instalação.'
changed=1
mv -f "$candidate" "$cfg"
reload_attempted=1
systemctl reload caddy
systemctl is-active --quiet caddy
systemctl is-active --quiet maracuja.service
printf 'Serviço pronto em loopback. O Caddy foi recarregado. Verifique DNS e HTTPS em https://%s\n' "$domain"
printf '%s\n' 'Para consultar o código de ativação somente no seu terminal privado, execute'
printf '%s\n' "sudo sed -n 's/^MARACUJA_SETUP_CODE=//p' /etc/maracuja/server.env"
