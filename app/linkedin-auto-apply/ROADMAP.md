# Roadmap — linkedin-auto-apply

> Objetivo: tornar o app fiável para uso real em Easy Apply, com filtragem real por país/código postal, upload correto do CV e uma UI que permita configurar tudo sem editar JSON à mão.

## Estado atual (2026-11-30)

Marcos M0, M1, M2 e M3 implementados e validados localmente:

| Verificação | Resultado |
|---|---|
| `cargo build` / `cargo build --release` | Sem erros nem warnings |
| `cargo test` | 51 testes unitários + 10 de integração = 61, todos verdes |
| Listagem em conta real (2026-11-30) | 16 vagas lidas da UI nova do LinkedIn (`componentkey`) e registadas como `LISTED`, sem candidaturas |
| Arranque do binário (debug e release) | Janela abre e mantém-se estável (sem `STATUS_ACCESS_VIOLATION`) |
| Seletor de CV nativo | Abre e fecha sem crash (substituiu o `rfd`, que crashava em testes) |
| `./scripts/package.ps1` | Gera `dist/linkedin-auto-apply-v0.1.0-windows-x64.zip` |
| Ícone/metadata do executável | Embutidos via `build.rs` + `assets/icon.ico` (`ProductName`/versão verificados) |
| CI Windows | `.github/workflows/ci.yml` **na raiz do repositório** (build, testes, release, pacote). Antes estava em subpasta da app e o GitHub não o descobria |
| Release público | **Não existe** — sem tags e sem GitHub Releases; o zip é apenas artefacto de CI |

**Pendente de validação humana:** dry-run completo numa conta real do LinkedIn
(login, uma pesquisa, uma vaga com CV anexado). O agente não executa login nem
submissões reais.

### Correcções de 2026-11-30

- **CDP**: eventos novos do Chrome/Brave (`Page.frameRequestedNavigation`) já não
  derrubam a ligação ao browser. Antes, o primeiro evento não reconhecido pelo
  `chromiumoxide 0.7` encerrava o handler e a app perdia o controlo do browser
  (`send failed because receiver is gone`), apesar de o browser continuar aberto.
- **Seletores**: a lista de vagas passou a usar
  `componentkey="job-card-component-ref-<id>"` (UI nova, classes ofuscadas),
  mantendo `li[data-occludable-job-id]` como fallback.
- **Filtro de país**: cidades portuguesas sem país explícito
  (ex.: "Vila Nova de Gaia (Híbrido)") deixam de ser descartadas; só é rejeitado
  o que nomeia outro país.
- **Login**: uma ligação perdida durante a espera de login termina com mensagem
  clara em vez de ficar 5 minutos a tentar.


## Visão do produto

App desktop nativo (Rust + egui) que:

1. Pesquisa vagas Easy Apply no LinkedIn com filtros de país, localização/código postal e palavras-chave.
2. Abre cada vaga e preenche o formulário com respostas guardadas.
3. Anexa o CV de forma real (via CDP), não por caminho no value do input.
4. Respeita limites diários, delays e `dry_run`.
5. Regista cada decisão em CSV e mostra progresso/log na UI.
6. Nunca executa pesquisas fora do país selecionado.

## Princípios

- `dry_run = true` por omissão.
- Uma alteração de cada vez; validar com `cargo build`, `cargo test` e um dry-run manual.
- Lógica pura (filtros, validação, construção de URLs) em módulos testáveis.
- Não inventar seletores/geoIds; validar no LinkedIn antes de fixar.
- Falhar com mensagem clara em vez de usar defaults silenciosos.

---

## Marco 0 — Base e segurança de configuração

**Objetivo:** evitar perda de configuração e preparar terreno para o resto.

| ID | Tarefa | Ficheiros | Critério de aceitação |
|---|---|---|---|
| M0-01 | Escrita atómica de `config.json`/`profile.json` (tmp + rename) | `src/ui.rs`, `src/config.rs` | Nunca deixa JSON corrompido a meio de uma escrita |
| M0-02 | Backup automático antes de sobrescrever (`*.bak`) | `src/config.rs` | Existe `.bak` após gravar |
| M0-03 | Mostrar erro se `config.json` for inválido; não substituir silenciosamente | `src/main.rs`, `src/ui.rs` | UI mostra erro e mantém ficheiro original |
| M0-04 | `load_saved` real (recarregar config/profile do disco) | `src/ui.rs` | Alterações externas aparecem ao clicar em “Recarregar” |
| M0-05 | `cargo test` + CI mínimo (build/test) | `.github/workflows/ci.yml`, `tests/` | Pipeline verde em push/PR |

**Saída:** configuração segura, sem perda de dados, com base de testes/CI.

---

## Marco 1 — Núcleo funcional (P0)

**Objetivo:** o app consegue candidatar-se de ponta a ponta sem falhas óbvias.

### 1.1 Upload real do CV

- [x] Criar `attach_file(page, path)` em `src/browser.rs`.
- [x] Usar CDP `DOM.setFileInputFiles` (confirmado em `chromiumoxide` 0.7).
- [x] Validar que o ficheiro existe, é `.pdf` e não está vazio.
- [x] Remover a tentativa de `input.value = RESUME_PATH` do JS.
- [x] Devolver erro claro se o LinkedIn não expuser `input[type=file]`.

**Aceitação:** num dry-run com upload obrigatório, o formulário chega ao passo de Submit sem `NEEDS_ANSWERS` por causa do CV.

### 1.2 Pesquisas por país + código postal

- [x] Criar `src/search.rs` com `SearchBuilder` (funções `plan`/`build_url`).
- [x] Campos: palavras-chave, país, cidade, código postal, remoto, `f_AL`, `f_TPR`.
- [x] Construir URL de pesquisa com `keywords` + `location` (ex.: `4000-000, Portugal`).
- [x] Mapear país para texto de localização; evitar `geoId` hardcoded sem validação.
- [x] Manter `config.searches` como modo avançado/fallback explícito.

**Aceitação:** selecionar Portugal + `4000-000` gera uma pesquisa com esses valores; selecionar Espanha não reutiliza pesquisas de Portugal.

### 1.3 Filtro de país consistente

- [x] Se nenhuma pesquisa corresponder ao país, mostrar aviso e não arrancar (sem fallback para todas).
- [x] Normalizar maiúsculas e acentos.
- [x] Adicionar `Status::SkippedCountry` ao CSV.
- [x] Melhorar leitura da localização do card/painel.

**Aceitação:** país sem pesquisas → zero pedidos; país com pesquisas → nenhuma vaga de outro país é processada.

### 1.4 Idioma com efeito real

- [x] Decidir: aplicar `language` ao browser (`--lang`, `Accept-Language`) e/ou aos termos de pesquisa.
- [x] Se não houver efeito útil, remover o seletor de idioma da UI.
- [x] Documentar a decisão.

**Decisão:** o idioma escolhido define o locale (`--lang`/`--accept-lang`) do
browser **quando o app o lança**. Com browser externo, mantém-se o locale desse
browser (documentado no README). A UI permanece em português.

**Aceitação:** a escolha de idioma altera algo observável (browser/pesquisa) ou deixa de existir.

### 1.5 Ciclo de vida do browser

- [x] Guardar o `Child` do browser numa `BrowserSession`.
- [x] Fechar/kill no fim, no Stop e no fecho da app.
- [x] Evitar perfis bloqueados e processos órfãos.

**Aceitação:** após parar/fechar, não fica nenhum processo `chrome/msedge` aberto pelo app.

### 1.6 Recuperação de `NEEDS_ANSWERS`

- [x] Guardar perguntas em falta numa lista persistente.
- [x] Adicionar ecrã “Perguntas pendentes” para o utilizador responder.
- [x] Ao gravar, atualizar `profile.json` e permitir nova execução.

**Aceitação:** uma pergunta em falta pode ser respondida na UI e a vaga seguinte já é preenchida.

---

## Marco 2 — Usabilidade e configuração (P1)

| ID | Tarefa | Ficheiros | Critério de aceitação |
|---|---|---|---|
| M2-01 | Editor de pesquisas (adicionar/remover/editar URLs e pré-visualizar) | `src/ui.rs` | Configurar pesquisas sem editar JSON |
| M2-02 | Editor de `answers` (pergunta/resposta) | `src/ui.rs`, `src/profile.rs` | Adicionar/editar respostas livremente |
| M2-03 | Editor de `choices` (radio/checkbox) | `src/ui.rs`, `src/profile.rs` | Escolher resposta por pergunta |
| M2-04 | Editor de `skip_keywords` | `src/ui.rs`, `src/profile.rs` | Adicionar/remover palavras de exclusão |
| M2-05 | Validação de email, telefone, código postal e números | `src/validation.rs`, `src/ui.rs` | Erros inline; não arranca com dados inválidos |
| M2-06 | Progresso em tempo real (vaga atual, processadas, restantes, ETA) | `src/ui.rs`, `src/linkedin.rs` | Barra de progresso e contadores atualizados |
| M2-07 | Tabela de países/idiomas com ISO, prefixo e formato postal | `src/countries.rs` | Mais países; prefixo substituído ao mudar de país |
| M2-08 | Recarregar config/profile a pedido | `src/ui.rs` | Botão “Recarregar” funcional |

**Saída:** o utilizador configura o app inteiro pela UI, com validação e feedback.

**Estado:** concluído. Editores nas abas Dados/Pesquisas/Respostas/Pendentes,
validação inline, progresso em tempo real, tabela de 33 países e botão
“Recarregar”.

---

## Marco 3 — Robustez da automação (P2)

| ID | Tarefa | Ficheiros | Critério de aceitação |
|---|---|---|---|
| M3-01 | Scroll infinito / botão Next na lista de vagas | `src/linkedin.rs` | Lê mais de uma página sem depender só de números |
| M3-02 | Deduplicação entre execuções via `applied.csv` | `src/logging.rs`, `src/linkedin.rs` | Não repete vagas já tratadas |
| M3-03 | CSV v2 com localização, país, motivo e duração | `src/logging.rs` | Compatível com CSV antigo (migração/headers) |
| M3-04 | Logger sem lock durante toda a execução (canal/thread dedicada) | `src/logging.rs`, `src/ui.rs` | UI não bloqueia; sem `MutexGuard` em awaits |
| M3-05 | Testes unitários de config, profile, search, validação e CSV | `tests/` | `cargo test` cobre caminhos felizes e erros |
| M3-06 | Teste manual dry-run documentado | `README.md` | Checklist de 1 pesquisa + 1 vaga |
| M3-07 | Empacotamento: ícone, metadata, release | `Cargo.toml`, assets | Binário release identificável |

**Saída:** automação mais resistente a mudanças do LinkedIn e a execuções repetidas.

**Estado:** M3-01 a M3-05 e M3-07 concluídos e verificados por testes/build
(M3-07 inclui ícone, metadata e zip versionado). M3-06 está documentado no
README; a execução manual do dry-run fica pendente (requer login real).

---

## Marco 4 — Extras (P3, opcional)

- [x] Suporte a múltiplos perfis de pesquisa (`Config.search_profiles`, `src/config.rs:4-16`; aba Pesquisas na UI).
- [x] Exportar relatório diário (CSV/JSON).
- [x] Histórico de execuções na UI.
- [x] Modo “apenas listar vagas” (sem candidatura).
- [x] Internacionalização da UI (PT/EN) — `src/i18n.rs` (`l(pt, en)`); pendente revisão da cobertura de strings.
- [x] Estatísticas: enviadas, puladas por motivo, taxa de sucesso.
- [x] Workspace operacional de 3 painéis (barra superior com Pause/Resume,
      lateral 220 px com navegação/filtros/ritmo, fila densa com `J`/`K` e
      inspetor + editor com contador de 300 caracteres e variáveis) —
      `src/ui.rs`, `src/queue.rs`, `src/templates.rs`, `src/theme.rs`.
- [x] Pacing visível na UI: pausa aleatória entre ações (45–120 s por omissão),
      intervalo entre envios e limite diário, com validação que bloqueia o
      arranque; pausa/retoma respeitada pela thread de automação
      (`src/linkedin.rs::run_with`).

---

## Ordem de execução

Concluída: M0 → M1 → M2 → M3, incluindo testes, documentação, CI e
empacotamento. No Marco 4 (opcional), as **Estatísticas**, o **Histórico
de execuções**, a **Exportação diária (CSV/JSON)** e o **Modo apenas
listar vagas** e a **Internacionalização PT/EN** (`src/i18n.rs`) estão
concluídos (abas Estatísticas/Histórico + `Logger::stats()`,
`group_by_day()`, `export_day()` em `src/logging.rs` e
`Config.list_only`/`Status::Listed`, e os **Perfis de pesquisa**
(`Config.search_profiles`, aba Pesquisas), com testes. O Marco 4 está
assim concluído, restando apenas revisão/cobertura extra.

## Critérios de saída do projeto

- [x] `cargo build --release` sem warnings.
- [x] `cargo test` verde (60 testes: 50 unitários + 10 de integração).
- [ ] Dry-run completo numa pesquisa real, com CV anexado.
- [x] País/código postal respeitados; zero pesquisas fora do país.
- [x] Nenhum processo de browser órfão.
- [x] Configuração persistida sem corrupção.
- [x] README com instruções atualizadas.

## Riscos e mitigação

| Risco | Impacto | Mitigação |
|---|---|---|
| LinkedIn muda o HTML | Alto | Seletores centralizados, screenshots em erro, dry-run |
| Definições de conta/ToS | Alto | Limites baixos, delays, uso por conta e risco |
| `DOM.setFileInputFiles` não suportado | Médio | Testar cedo; fallback com aviso claro |
| GeoIds/localizações inconsistentes | Médio | Usar `location` textual validada; não hardcodar sem teste |
| Idioma do LinkedIn é por perfil | Médio | Aplicar `--lang`/`Accept-Language` ou remover a opção |
| Config inválida apagada | Alto | Escrita atómica + backup + erro visível |

## Definição de “done” por tarefa

- Código compila sem warnings.
- Comportamento validado manualmente ou por teste.
- Erros têm mensagem clara para o utilizador.
- Documentação/README atualizado quando a configuração muda.
- Sem regressões no fluxo `dry_run`.
