# linkedin-auto-apply

App desktop nativa (Rust + egui) para candidaturas **Easy Apply** no LinkedIn,
com um browser real controlado por CDP (Chrome DevTools Protocol).

> ⚠️ Automação viola os Termos de Uso do LinkedIn. Risco de restrição ou
> banimento da conta. Teto sensato: **10–20 candidaturas/dia**. Use por sua
> conta e risco. Mantenha `dry_run = true` até validar o fluxo manualmente.

## Onde está o projecto

Todo o código, a documentação de uso e o roadmap vivem em
[`app/linkedin-auto-apply/`](app/linkedin-auto-apply/):

- [`README.md`](app/linkedin-auto-apply/README.md) — instalação, configuração, modos de pesquisa, CSV, problemas comuns.
- [`ROADMAP.md`](app/linkedin-auto-apply/ROADMAP.md) — marcos, estado, riscos e critérios de saída.

## Requisitos

- Windows 10/11 (o seletor de CV usa `GetOpenFileNameW`).
- Rust estável — testado com 1.100.0; necessário apenas se quiseres recompilar.
- Chrome, Edge ou Brave instalado, ou browser já aberto com `--remote-debugging-port`.

## Comandos rápidos

```powershell
cd app\linkedin-auto-apply
cargo test                  # 50 unitários + 10 de integração
cargo build --release       # target\release\linkedin-auto-apply.exe
cargo fmt
.\scripts\package.ps1       # dist\linkedin-auto-apply-v0.1.0-windows-x64.zip
```

## Como rodar

Já existe um build release local (compilado e verificado a abrir sem crash):

```powershell
.\app\linkedin-auto-apply\target\release\linkedin-auto-apply.exe
```

Ou descomprimir `app\linkedin-auto-apply\dist\linkedin-auto-apply-v0.1.0-windows-x64.zip`
para uma pasta, copiar `config.example.json` → `config.json` e
`profile.example.json` → `profile.json`, e correr o executável.

Na primeira execução: escolher país, preencher Dados/Pesquisas/Respostas,
anexar o CV PDF, **Validar**, **Iniciar automação** (`Ctrl+Enter`) e fazer
login no LinkedIn na janela do browser que abre. Manter `dry_run = true`.

## CI e releases

- CI: [`.github/workflows/ci.yml`](.github/workflows/ci.yml) — Windows, build de todos os alvos, testes, build release e empacotamento do zip como artefacto.
- **Ainda não existe nenhum release publicado** no GitHub (sem tags e sem GitHub Releases). Já existe build release local (`target\release\` + `dist\`); publicar uma release/tag é um passo manual pendente.

## Ficheiros locais

`config.json`, `profile.json`, `pending_questions.json`, `applied.csv`,
`chrome-profile/`, `debug/` e `target/` são gerados em tempo de execução/build
e estão no `.gitignore`. Os exemplos seguros são `config.example.json` e
`profile.example.json`.
