# linkedin-auto-apply

App desktop nativo (Rust + egui) para candidaturas **Easy Apply** no LinkedIn,
com um navegador real controlado por CDP (Chrome DevTools Protocol).

> ⚠️ **Leia antes de usar**
>
> - Automação **viola os Termos de Uso do LinkedIn**. O risco real é a conta ser
>   **restrita ou banida**. Use por sua conta e risco.
> - O app traz proteções (limite diário, delays aleatórios, intervalo entre
>   envios e `dry_run`), mas nenhum script é indetectável.
> - **Nunca rode com volume alto**: 10–20 candidaturas/dia é o teto sensato.
> - Só funciona com vagas de **Easy Apply** (formulário dentro do LinkedIn).

## O que faz

- **Workspace operacional de 3 painéis**: barra de navegação (220 px) com
  filtros da fila e controles de ritmo, fila densa e com scroll no centro
  (vaga, empresa, local, estado e duração, com navegação `J`/`K` ou setas) e
  inspetor + editor à direita: **abrir a vaga no LinkedIn** (botão ou duplo-clique
  na linha), ações sobre o registo (**Candidatada**, **Pendente**, **Falhou**,
  **Eliminar**) e editor de respostas com contador de 300 caracteres e
  variáveis `{{first_name}}`, `{{phone}}`, etc.
- **Pause/Resume global** na barra superior e controlos de pacing visíveis
  (pausa aleatória entre ações, intervalo entre envios e limite diário).
- Interface completa: perfil, pesquisas, respostas e perguntas pendentes.
- Pesquisas geradas a partir de **país + cidade/código postal + palavras-chave**
  (ou modo manual com URLs próprias), sempre filtradas pelo país escolhido.
- **CV em PDF** escolhido por seletor de ficheiro e anexado de verdade via
  `DOM.setFileInputFiles` (não escreve o caminho no `value` do input).
- Preenche o formulário com respostas guardadas, escolhe opções de rádio e
  assinala checkboxes.
- Regista cada vaga num CSV (v2) com localização, país, motivo e duração.
- Secção **Estatísticas**: totais de todas as execuções — enviadas, taxa de
  sucesso e vagas puladas por motivo.
- Secção **Histórico**: registos do CSV agrupados por dia (mais recente
  primeiro), com estado, empresa, localização e ligação para a vaga.
- Exportação de relatório diário em **CSV ou JSON** a partir do Histórico.
- Modo **apenas listar vagas**: regista as vagas no CSV sem abrir formulários
  nem candidatar-se (não consome o limite diário).
- Guarda perguntas sem resposta em `pending_questions.json` para responder na
  UI; a execução seguinte já as preenche.
- Fecha o navegador que lançou (Stop, fim da execução ou fecho da app), sem
  processos órfãos.

## Requisitos

- Windows 10/11 (o seletor de CV usa a API nativa `GetOpenFileNameW`).
- Rust estável — testado com **1.100** (`rustup update stable`).
- Chrome, Edge ou Brave instalado (deteção automática) **ou** um browser já
  aberto com `--remote-debugging-port`.

## Compilar e correr

```powershell
cd linkedin-auto-apply
cargo run --release
```

Binário: `target\release\linkedin-auto-apply.exe`.

Criar um zip de distribuição (executável + README + ficheiros de exemplo):

```powershell
./scripts/package.ps1
# resultado: dist\linkedin-auto-apply-v0.1.0-windows-x64.zip
```

O ícone e a metadata do executável são embutidos no build a partir de
`assets/icon.ico` (ver `build.rs`). Para regenerar o ícone:

```powershell
./scripts/make-icon.ps1
```

## Modos de execução (barra lateral)

A barra lateral traz o **Modo de execução** com três opções — cada uma guarda
`dry_run`/`list_only` em `config.json` de imediato (não é preciso passar pela
Configuração nem editar JSON) e é mostrada depois como *chip* na barra superior:

| Modo | `list_only` | `dry_run` | Comportamento |
|---|---|---|---|
| **Apenas listar vagas** | true | true | Lê e filtra as vagas, regista no CSV. Não abre formulários nem gasta o limite diário. |
| **Dry run (preencher sem enviar)** | false | true | Preenche o formulário Easy Apply todo, mas nunca clica em Submeter. |
| **Envio real** | false | false | Submete candidaturas a sério, com intervalo e limite diário. |

A escolha persiste entre sessões e volta a aparecer selecionada ao reabrir a
app. Enquanto a automação corre, o seletor fica desactivado.

## Primeira execução

1. O app abre no **Fila** (workspace). Na barra lateral, em **Modo de
   execução**, escolha **Apenas listar vagas** (ou **Dry run**) — ao clicar, a
   escolha fica guardada.
2. Em **Idioma e país**, escolha o idioma e o país. O país:
   - filtra as pesquisas e as vagas processadas;
   - aplica automaticamente o prefixo telefónico ao número guardado;
   - define o formato esperado do código postal.
3. Na secção **Dados**, preencha nome, email, telefone, ligações e escolha o
   **PDF do currículo** com **Anexar PDF**.
4. Na secção **Pesquisas**, defina palavras-chave e cidade/código postal (modo
   automático) ou cole URLs do LinkedIn (modo manual).
5. Na aba **Respostas**, ajuste as respostas de texto/escolha e as palavras de
   exclusão.
6. Clique em **Validar** e depois em **Iniciar automação**.
7. Na primeira vez, o browser abre com um perfil vazio (`chrome-profile/`):
   **faça login no LinkedIn nessa janela**. A sessão fica guardada.
8. Com o modo **Apenas listar** ou **Dry run** o formulário pode ser preenchido
   até ao fim, mas nada é submetido. Confirme no CSV antes de mudar para
   **Envio real**.

Atalho: `Ctrl+Enter` inicia a automação.

A secção **Estatísticas** agrega o CSV de todas as execuções:
enviadas, taxa de sucesso (enviadas ÷ tentativas), dry runs e puladas por
motivo. A secção **Histórico** mostra os registos agrupados por dia, mais
recente primeiro; cada dia resume vagas, enviadas, puladas e falhadas, e
cada linha liga à vaga no LinkedIn. Os botões **CSV**/**JSON** de cada dia
exportam `report-<dia>.csv` ou `report-<dia>.json` para a pasta do
`applied.csv` (o caminho completo aparece na mensagem de confirmação).

## Modos de pesquisa

| Modo | Config | Comportamento |
|---|---|---|
| Automático | `auto_searches: true` | Gera uma URL por combinação de palavra-chave × localização. A localização é `código postal, país` (ou `cidade, país`); sem ambos, usa o país. |
| Manual | `auto_searches: false` | Usa as URLs de `searches`, mas **descarta** as que não pertencem ao país. Sem URLs válidas, a execução não arranca. |

Nunca há fallback silencioso para outro país. As URLs geradas incluem
`f_AL=true` (Easy Apply), `f_TPR=r86400` (últimas 24 h) e, opcionalmente,
`f_WT=2` (remoto).

## Campos de configuração

`config.json` é gerido pela UI, mas pode ser editado com a app fechada. Há
backup `.bak` e escrita atómica; JSON inválido é preservado como
`config.json.invalid-<timestamp>.bak` e o erro aparece na UI.

Se `user_data_dir` apontar para o perfil normal do navegador
(ex.: `%LOCALAPPDATA%\BraveSoftware\Brave-Browser\User Data`), a app abre esse
mesmo perfil — com os teus logins e cookies — através de uma junction em
`%LOCALAPPDATA%\linkedin-auto-apply\browser-profile`. É necessário porque o
Chromium 136+ (Brave incluído) ignora `--remote-debugging-port` quando o
`--user-data-dir` é o caminho predefinido. Nesse modo o navegador tem de estar
fechado antes de arrancar a app e é fechado no fim da execução.

| Campo | Significado |
|---|---|
| `launch_browser` | `true`: o app abre o browser. `false`: liga-se a um browser já aberto na porta `cdp_port`. |
| `browser_path` | Vazio = deteta Brave/Chrome/Edge; ou caminho do executável. |
| `user_data_dir` / `profile_directory` | Diretório de perfil. Pode ser o perfil normal do navegador (`...\Brave-Browser\User Data`) para reutilizar os logins existentes, ou um perfil dedicado. |
| `language` / `country` | Idioma e país escolhidos. O país é obrigatório no modo automático. |
| `city` / `postal_code` | Localização usada nas pesquisas. O código postal tem prioridade sobre a cidade. |
| `keywords` | Palavras-chave do modo automático (uma por linha na UI). |
| `auto_searches` | `true` gera pesquisas; `false` usa `searches`. |
| `remote_only` | Acrescenta `f_WT=2` (apenas remoto). |
| `searches` | URLs manuais (modo avançado/fallback explícito). |
| `resume_path` | PDF escolhido pelo seletor de ficheiros. |
| `max_pages_per_search` | Páginas lidas por pesquisa (botão Next, paginação ou scroll). |
| `max_applications_per_day` | Limite duro de envios reais por dia (máx. 50; aviso acima de 20). |
| `application_interval_ms` | Intervalo mínimo entre envios (padrão 15 min). |
| `min_delay_ms` / `max_delay_ms` | Pausa aleatória entre ações. |
| `dry_run` | `true` = preenche e descarta no fim, sem submeter. |
| `list_only` | `true` = apenas regista as vagas (`LISTED`), sem abrir formulários nem candidatar-se; não consome o limite diário e não exige CV. |
| `log_file` | CSV de registo (padrão `applied.csv`). |
| `screenshot_on_error` | Guarda PNG em `debug/` quando algo falha. |

`interactive` é legado (o fluxo atual é todo na UI) e pode ser ignorado.

## CV (PDF)

- O botão **Anexar PDF** abre o seletor nativo do Windows.
- O ficheiro tem de existir, ser `.pdf` e não estar vazio; caso contrário a
  validação bloqueia o arranque.
- No formulário, o upload é feito por CDP sobre o `input[type=file]`; se o
  LinkedIn não expuser o input, a vaga fica como `NEEDS_ANSWERS`.

## Perguntas pendentes

Quando uma pergunta não tem resposta, a vaga é registada como `NEEDS_ANSWERS` e
a pergunta entra na aba **Pendentes**. Ao gravar uma resposta:

- é criada/atualizada uma regra em `profile.json` (os aliases são fundidos, sem
  duplicar regras equivalentes);
- respostas do tipo ficheiro atualizam o `resume_path`;
- a pergunta sai da lista persistida.

## Ficheiros gerados

| Ficheiro | Conteúdo |
|---|---|
| `config.json` | Configuração (pode conter caminhos pessoais). |
| `profile.json` | Respostas com dados pessoais. |
| `pending_questions.json` | Perguntas por responder. |
| `applied.csv` | Registo v2: `timestamp,job_id,titulo,empresa,localizacao,pais,url,status,observacao,duracao_ms`. |
| `report-<dia>.csv` / `report-<dia>.json` | Relatório diário exportado a partir do Histórico. |
| `chrome-profile/` | Perfil do browser (sessão LinkedIn). |
| `debug/*.png` | Capturas de erro, se ativado. |

Estes ficheiros estão no `.gitignore`; os exemplos `config.example.json` e
`profile.example.json` são seguros para partilhar.

Estados do CSV: `SENT`, `DRY_RUN`, `LISTED`, `SKIPPED_ALREADY_APPLIED`,
`SKIPPED_KEYWORD`, `SKIPPED_COUNTRY`, `NO_EASY_APPLY`, `NEEDS_ANSWERS`,
`FAILED`. `LISTED` (modo "apenas listar") não deduplica: a vaga pode ser
candidatada numa execução normal posterior.

## Comandos

```powershell
cargo build                 # debug
cargo test                  # 50 testes unitários + 10 de integração (60)
cargo build --release
cargo fmt
./scripts/make-icon.ps1     # regenera assets/icon.ico
./scripts/package.ps1       # zip de release
```

CI: `.github/workflows/ci.yml` **na raiz do repositório** (Windows: build de
todos os alvos, testes, build release e pacote). O zip é publicado como
artefacto da CI; ainda não existe nenhum release publicado no GitHub.

## Arquitetura

```
build.rs           → ícone e metadata do executável (Windows)
src/main.rs        → arranque, carregamento tolerante de config/profile
src/ui.rs          → ecrãs, editores, validação de formulário, thread da automação
src/theme.rs       → design system (cores, tipografia, componentes egui)
src/file_picker.rs → seletor nativo de PDF (GetOpenFileNameW)
src/browser.rs     → BrowserSession/CDP, lançamento, eval JS, upload, screenshots
src/linkedin.rs    → fluxo Easy Apply, filtro de país, paginação, pendentes
src/search.rs      → geração/filtragem de pesquisas, encoding de URLs
src/countries.rs   → países, prefixos, locales, formatos postais
src/validation.rs  → validação pré-execução e pesquisa de respostas
src/profile.rs     → respostas/escolhas/aliases
src/pending.rs     → store de perguntas pendentes
src/logging.rs     → CSV v2, migração do v1, deduplicação e contagens
src/persist.rs     → escrita atómica, backups e recuperação de JSON inválido
src/config.rs      → schema de config.json
```

Fluxo por vaga: lista cards → abre detalhes → Easy Apply → preenche passos →
anexa CV se necessário → **Submit** (se `dry_run: false`) → CSV → delay.

## Checklist de dry-run (manual)

1. `dry_run` ativo e `max_applications_per_day` ≤ 5.
2. Uma palavra-chave e um código postal do país escolhido.
3. **Validar** sem erros; confirmar o número de pesquisas.
4. Iniciar e observar a primeira vaga: campos preenchidos, CV anexado (se
   pedido) e nenhum clique em Submit.
5. Confirmar no CSV: linhas `DRY_RUN` e/ou `NEEDS_ANSWERS` com localização e
   país corretos.
6. Parar a automação e confirmar que não ficou nenhum processo do browser.
7. Só então equacionar `dry_run = false`.

## Limitações conhecidas

- Campos *typeahead* (empresa/universidade) podem não casar com as respostas.
- Perguntas fora do padrão (ensaios, assessments) ficam `NEEDS_ANSWERS`.
- O LinkedIn muda o HTML com frequência; os seletores estão centralizados em
  `src/linkedin.rs` (`JS_*`). Use `screenshot_on_error` para depurar.
  Desde 2026-11 a lista de vagas usa `componentkey="job-card-component-ref-<id>"`
  com classes ofuscadas; `li[data-occludable-job-id]` fica como fallback.
- O motor CDP (`chromiumoxide 0.7`) não conhece eventos novos do Chrome/Brave
  (`Page.frameRequestedNavigation`). Esses eventos são ignorados de propósito em
  `src/browser.rs`; não os trate como erro fatal, ou a app perde o controlo do
  browser (o browser continua aberto e a app mostra *send failed because
  receiver is gone*).
- O idioma altera o locale do browser **apenas quando o app o lança**
  (`--lang`/`--accept-lang`); com browser externo, o locale é o do browser.
- A UI tem textos em português e inglês através de `src/i18n.rs` (`l(pt, en)`),
  com `config.language = "English"` para inglês; por omissão é português. O
  mesmo campo controla o locale do browser quando a app o lança.
- Só Windows (picker nativo; `taskkill` no fecho do browser).

## Problemas comuns

| Sintoma | Causa provável / solução |
|---|---|
| `STATUS_ACCESS_VIOLATION` ao abrir | Versões antigas usavam `rfd`; o seletor nativo atual não tem esse problema. Recompile. |
| Perfil bloqueado / browser não abre | Feche processos `chrome`/`msedge` antigos ou apague `chrome-profile/SingletonLock`. |
| Nenhuma vaga processada | País sem pesquisas correspondentes, palavras-chave vazias ou modo manual sem URLs do país. A validação indica o motivo. |
| `NEEDS_ANSWERS` repetido | Responda na aba **Pendentes** ou ajuste os `match` em **Respostas**. |
| Login perdido | O perfil dedicado não guardou a sessão; repita o login na janela do app. |
