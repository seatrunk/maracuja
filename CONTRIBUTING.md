# Contribuindo com o Maracujá / Contributing to Maracujá

Obrigado pelo interesse em contribuir com o **Maracujá**! Este guia vale para correções de bugs, melhorias de interface, novos conectores de agentes e documentação.

Thank you for your interest in contributing to **Maracujá**! This guide covers bug fixes, UI improvements, agent connectors, and documentation.

---

## Antes de começar / Before You Start

- Para **falhas de segurança**, **não abra issue nem PR público**. Siga [SECURITY.md](SECURITY.md) e escreva para `oi@maracuja.cc`.
- Para mudanças grandes ou novos recursos, abra uma issue primeiro para alinharmos a direção antes de investir tempo em código.
- Todas as contribuições são aceitas sob a licença **GNU AGPL-3.0** ([LICENSE](LICENSE)).

## Princípios do projeto / Project Principles

1. **Binário único em Rust + SQLite**: sem Node.js, npm, CDN ou banco de dados externo.
2. **Segurança por padrão**:
   - Proibido código `unsafe` em `src/`.
   - Proibido `innerHTML`, `outerHTML`, `document.write` ou `eval` em `web/` (use APIs DOM seguras).
   - Toda ação sensível (escritas no GitHub, permissões de agentes, mudanças de acesso) exige aprovação humana explícita.
   - Isolamento estrito por projeto: nunca vaze dados, bots ou eventos entre projetos.
3. **Interface leve e rápida**: mantenha o peso dos arquivos de `web/` dentro do orçamento validado por `tests/api.py`.
4. **Migrações seguras**: alterações de esquema SQLite devem ser retrocompatíveis com bancos existentes.
5. **Bilinguismo**: textos novos da interface devem funcionar em PT-BR e EN.

## Fluxo de Pull Request / Pull Request Workflow

1. Faça um fork do repositório e crie um branch descritivo a partir de `main`:
   ```sh
   git checkout -b fix/descricao-curta
   ```
2. Faça alterações focadas e bem testadas. Não misture refatorações não relacionadas no mesmo PR.
3. Rode toda a suíte de validação localmente antes de abrir o PR:
   ```sh
   cargo fmt --check
   cargo clippy --locked --release --all-targets -- -D warnings
   cargo test --locked --release
   cargo build --locked --release
   python3 tests/api.py
   ```
4. Se alterou proxy reverso ou cabeçalhos HTTPS, valide também com Caddy + OpenSSL:
   ```sh
   python3 tests/caddy.py
   ```
5. Abra o Pull Request para `main` preenchendo o template de PR. Todos os PRs passam por CI (`Maracujá / check`) e revisão antes do merge.

## Convenções de commit / Commit Style

Use mensagens claras e objetivas no estilo Conventional Commits:
- `feat: ...` para novos recursos
- `fix: ...` para correções de bugs
- `docs: ...` para documentação
- `refactor: ...` para refatorações sem mudança de comportamento
- `test: ...` para testes
- `chore: ...` para manutenção e infraestrutura
