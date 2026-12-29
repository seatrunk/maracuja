## Resumo / Summary

Descreva de forma objetiva o que este PR altera e por quê.

## Issue relacionada / Related Issue

Fixes #

## Checklist antes de pedir revisão / Pre-review Checklist

- [ ] `cargo fmt --check` passou sem diferenças
- [ ] `cargo clippy --locked --release --all-targets -- -D warnings` passou sem alertas
- [ ] `cargo test --locked --release` passou
- [ ] `python3 tests/api.py` passou
- [ ] Nenhum uso de `unsafe` (Rust) nem `innerHTML` / `eval` (`web/`)
- [ ] Isolamento por projeto e aprovação humana preservados
- [ ] Concordo em licenciar esta contribuição sob **GNU AGPL-3.0**
