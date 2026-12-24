# Plano de implementação (tarefas)

Legenda: `[P]` = paralelizável com as outras `[P]` da fase · **Refs** = requisitos atendidos · marque `[x]` ao concluir.

Base do código: **fork divergente do Handy** ([ADR-0001](../docs/adr/0001-fork-do-handy-como-base.md)). Cada tarefa leva uma destas marcações:

- **Adaptar**: o Handy já tem a funcionalidade. A tarefa é verificar contra os `AC-*`, escrever os testes que faltam, trazer o trecho alterado para o padrão das rules e renomear.
- **Estender**: o Handy tem uma parte. Reaproveitar o que existe e construir o que falta (a lacuna vem descrita).
- **Migrar**: o Handy faz de um jeito que as rules/specs não aceitam; trocar preservando os dados do usuário.
- **Sem marcação**: construir do zero.

Código herdado segue a política do [plan.md §11](architecture/plan.md#11-engenharia-governada-pelas-ecc-rules): as rules valem para o que for alterado, e a cobertura sobe em catraca.

## Escopo v1

Conforme o [ADR-0002](../docs/adr/0002-escopo-v1.md), o release v1 = **ditado + notetaker de reuniões + todas as telas**. Tarefas marcadas **(v1.1+)** estão fora do escopo; as demais listadas nas fases 0–3 são v1. O plano original era um `bun run tauri build` local sem updater; na prática o release passou a sair pelo `release.yml` com updater próprio (ver T-049).

**Status em 2026-12-24:** a v1 está publicada: `1.0.0` (2026-10-10), `1.0.4` (2026-10-12) e `1.0.5` (2026-12-09). O que falta está em [Ordem do que falta](#ordem-do-que-falta), levantado em [levantamento-pendencias.md](../docs/research/levantamento-pendencias.md).

**Windows ARM64 fora da publicação** (decisão do usuário, 2026-12-24): não há usuários conhecidos. Os workflows geram Windows x64, macOS e Linux.

**Compilação e testes no GitHub** (decisão do usuário, 2026-12-24): testes Rust, clippy, cobertura e Playwright rodam no GitHub Actions, por pull request para a branch de integração. A aceitação é do usuário, no app atualizado.

## Ordem do que falta

Aprovada pelo usuário em 2026-12-24. Toda tarefa aberta deste arquivo aparece aqui uma vez.

| Etapa                            | Tarefas                                                                                                                                                                                         |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1.0.6** — fechar a v1          | T-130 (HTTPS), T-121 e T-122 (espaços), T-057 (notas por voz), T-131 (tela de reuniões), T-046 (dados e privacidade), T-132 (CI verde)                                                          |
| **Aceitação da 1.0.6** — usuário | T-119 e T-120 (Teams e Zoom), T-044, T-045, T-093, T-100 (Azure DevOps), aceitação do Papel & Anil e do Vidro & Anil                                                                            |
| **1.1** — qualidade e áudio      | T-129 com T-017 (medição, modelo, vocabulário), T-133 (áudio de reunião), T-134 (atalho), T-135 (opções sem tela), T-116 (Codex e Claude), T-123 e T-124 (arquivos), T-125 a T-127 (legenda)    |
| **1.2** — texto inteligente      | T-051 e T-055 (limpeza por IA), T-052 (snippets), T-053 (substituições), T-054 (estilos), T-128 (legenda em português, se passar na T-125)                                                      |
| **1.3** — voz                    | T-056 (modo comando)                                                                                                                                                                            |
| **Sem data**                     | T-041 (resto da Flow Bar, adiado para a v2), T-082 (quem falou), T-136 (mais apps de reunião), T-081, T-032, T-085, T-084 e T-105 a T-107 e T-109 (macOS e Linux), T-049 (assinatura de código) |

## Fluxo de cada tarefa

Não há definição de pronto própria: vale o workflow das ECC rules (`rules/common/development-workflow.md`, `testing.md`, `code-review.md`, `git-workflow.md`). Na prática:

1. **Pesquisa/reuso** antes de adicionar dependência ou código novo — skill `search-first`.
2. **Planejamento** para tarefas complexas — `ecc:planner`.
3. **TDD** (RED → GREEN → REFACTOR) com a cobertura exigida pelas rules — `tdd-workflow` / `ecc:tdd-guide`, `rust-testing`, `react-testing`. Os `AC-*` da spec viram os testes.
4. **Revisão** — `ecc:code-reviewer` + `ecc:rust-reviewer` / `ecc:typescript-reviewer` / `ecc:react-reviewer`; `ecc:security-reviewer` nos gatilhos de segurança.
5. **Verificação** — `verification-loop` com resultado PASS.
6. **Commit** convencional (`feat:`, `fix:`…).
7. Se o **comportamento de produto** mudou, atualizar a spec da feature.

---

## Fase 0 — Fundação

- [x] **T-000** **Avaliar fork do Handy × começar do zero.** Resultado: **fork divergente** do Handy (commit `29bd2c0`) com cherry-pick seletivo das correções do upstream. A avaliação dos 6 critérios está no [ADR-0001](../docs/adr/0001-fork-do-handy-como-base.md). Foi feita só lendo o código (sem toolchain Rust na máquina), por isso a T-001 tem um portão de execução.
- [x] **T-001** **Fork + rebranding + portão no Windows.**
  - Criar o repositório a partir do Handy em `29bd2c0`, com remote `upstream`.
  - Renomear para **Transcreve.ai** (`identifier` `br.com.creator4all.transcreve.ai`; slug `transcreve-ai`; variáveis de ambiente `TRANSCREVE_*`): nome, ícones e logo (barras de som), textos, `sponsor-images/`. Updater: remover o endpoint e a chave do Handy e deixar o updater desligado até a T-049. Manter o `LICENSE` MIT com o copyright do Handy e acrescentar `Copyright (c) 2026 Creator4all`. O empacotamento Linux/macOS herdado (incluindo Nix) é mantido e renomeado, não removido.
  - Janela principal do Handy = `hub`; overlay `recording_overlay` = `flowbar`.
  - Instruções para agentes: o `CLAUDE.md` herdado aponta para o `AGENTS.md` do Handy. Reescrever o `CLAUDE.md` para apontar para `specs/` e para a hierarquia da [constituição](constitution.md) (ECC rules > specs). Do `AGENTS.md`, manter os comandos e a visão da arquitetura; remover o fluxo de PR/issues do repositório do Handy. Avaliar remover o `CRUSH.md`.
  - Bloquear push acidental para o Handy: `git remote set-url --push upstream no_push`.
  - Toolchain Windows (conforme o `BUILD.md` do Handy), documentada no README: Rust stable (rustup), Bun, Visual Studio Build Tools 2022 com a carga "Desenvolvimento para desktop com C++" (MSVC), CMake no `PATH` e Vulkan SDK (LunarG; define `VULKAN_SDK`, usado pelo backend Vulkan do whisper). Após instalar, abrir um terminal novo.
  - **Portão (smoke manual no Windows 11)**: `bun run tauri dev` sobe; ditado local chega ao Bloco de Notas, ao Chrome e ao VS Code; o clipboard anterior é restaurado; o overlay não rouba o foco; `cargo test` passa. Se falhar de forma estrutural, reabrir o ADR-0001.
  - Depende de: T-000.
- [x] **T-001a** **Baseline ECC do código herdado.**
  - `cargo llvm-cov` e cobertura do frontend para registrar a baseline.
  - `clippy -D warnings`: corrigir, ou usar `allow` com justificativa.
  - Configurar `cargo deny` (fontes git permitidas explicitamente e pinadas por `rev`) e `cargo audit`.
  - Inventariar arquivos com mais de 800 linhas e `unwrap` em produção.
  - Revisar os 50 usos de `unsafe` com `ecc:security-reviewer`.
  - Fins de linha: com `core.autocrlf=true`, o checkout no Windows vem em CRLF e o `format:check` (Prettier com `endOfLine: lf`) falha em todos os arquivos. Adicionar `.gitattributes` (`* text=auto eol=lf`).
  - Saída: seção "Exceções herdadas" no ADR-0001 e a meta de catraca.
  - Depende de: T-001. — Refs: `rules/common/testing.md`, `rules/common/code-review.md`, `rules/rust/*`
- [x] **T-002** [P] **Estender** CI do Handy. Hoje: `cargo test` só no Ubuntu, ESLint, Prettier, checagem de traduções, smoke de Playwright e builds por plataforma. Acrescentar: job `windows-latest`, `clippy -D warnings`, cobertura (`cargo llvm-cov` + testes do frontend) com catraca sobre a baseline da T-001a, `cargo audit`, `cargo deny check`. Depende de: T-001a. — Refs: FR-011-26
- [x] **T-003** [P] **Adaptar** logging (`log` + `tauri-plugin-log`): auditar os logs herdados para garantir que não gravam texto transcrito, prompts nem chaves; configurar o caminho `%LOCALAPPDATA%\br.com.creator4all.transcreve.ai\logs` (`app_log_dir` do Tauri). — Refs: FR-011-03, AC-011-03
- [x] **T-004** [P] **Adaptar** SQLite (`rusqlite` + `rusqlite_migration`, `managers/history.rs`): alinhar o schema ao [data-model](architecture/data-model.md) com migrações novas, sem perder o histórico; domínios novos com repositórios por trait. — Refs: [data-model](architecture/data-model.md)
- [x] **T-005** [P] **Adaptar** settings (`settings.rs`, `settings.json` via `tauri-plugin-store`) para o schema versionado do data-model; i18n: o Handy tem `pt` e mais 25 idiomas. Manter **só pt-BR e en** (decisão do ADR-0002); remover os demais locales (skill `i18n-sync`). — Refs: NFR-010-03
- [x] **T-006** [P] **Adaptar** IPC: `tauri-specta` já gera `src/bindings.ts`; alinhar comandos e erros ao envelope `ok/error` do contrato. — Refs: [contracts §5](architecture/contracts.md#5-ipc-tauri)
- [x] **T-007** **Adaptar** instância única, autostart e bandeja (já existem no Handy): verificar contra os AC e ajustar o menu à FR-010-14. — Refs: FR-010-13..15, FR-010-18
- [x] **T-008** [P] **Direção de design** (`rules/web/design-quality.md`): estilo, paleta, tipografia e tokens a partir dos prints do Wispr, com as skills `frontend-design-direction` / `design-system`. Saída: `DESIGN.md` + tokens. Antes de T-040/T-042. Direção substituída por **Papel & Anil** ([ADR-0003](../docs/adr/0003-identidade-visual-papel-e-anil.md)); implementação em etapas (tokens/fontes, shell, Início, …) conforme `docs/design/proposta-ui.html`. Etapas 1–6 concluídas no frontend; aceitação nativa e limites registrados no acompanhamento do redesign abaixo. — Refs: F001, NFR-010-05
- [x] **T-009** [P] **Base de testes E2E**: Playwright nas webviews (`e2e-testing`) + `windows-desktop-e2e` (pywinauto/UI Automation) para fluxos nativos, com fonte de áudio WAV em builds de teste. Inclui fixtures WAV pt-BR (fala curta/longa com muletas) usados também pela T-035. — Refs: `rules/common/testing.md`, F002 notas técnicas

## Redesign Papel & Anil — acompanhamento

- [x] Etapas 1–3: tokens e fontes, shell/rail e Início.
- [x] Etapa 4: backend de origem/ícones e UI do Notetaker.
- [x] Etapa 5: Configurações com sub-navegação e Transcrição → Modelos.
- [x] Etapa 6 (frontend): Dicionário com três grupos, prévia aproximada, persistência de vocabulário/muletas, estados vazios/erro; overlays nos tokens `--ov-*`; acessibilidade axe e teclado. Substituições e aprendizado continuam fora da v1, documentados em FR-010-28.
- [x] Regressão visual: 36 prints `stage6-*` em `docs/design/screens/`, 900/1280/1600 px, claro/escuro (Início, Notetaker, Modelos e três grupos do Dicionário).
- [ ] Aceitação no app nativo com backend real: janela/processo Transcreve.ai não estava aberto durante esta etapa; testes usam Chromium com IPC Tauri simulado. Não foi iniciado outro `tauri dev`. Gravação, colagem, persistência em disco e comportamento de foco das janelas requerem smoke nativo.
- [ ] Auditoria manual com leitor de tela e latência: axe/teclado automatizados não concluem a T-085.

Evidências e limites: [relatório da etapa 6](../docs/design/stage6-validation.md).

## Fase 1 — Ditado (v1)

### Áudio e STT

- [x] **T-010** **Adaptar** engine de áudio (`audio_toolkit/audio/`, `managers/audio.rs`: cpal + rtrb + rubato, visualizer → evento `mic-level`): verificar reamostragem 16 kHz, níveis a 30 Hz, troca de dispositivo e fan-out. — Refs: FR-002-10, FR-002-20, FR-001-05
- [x] **T-011** **Adaptar** VAD (Silero v4 + Earshot, `audio_toolkit/vad/`): aparar silêncio e "nada ouvido". — Refs: FR-002-14, FR-003-11
- [x] **T-012** **Estender** (refatorar) `managers/transcription.rs` (2.529 linhas, centrado no motor local) para o trait `SttProvider` + orquestrador com retry/fallback, dividindo o arquivo por domínio. — Refs: [contracts §2](architecture/contracts.md#2-sttprovider), FR-003-16
- [x] **T-013** [P] **Adaptar** provedor local whisper (`transcribe-cpp`): ciclo de vida do modelo e descarregar por ociosidade (existem), dicas de vocabulário (`custom_words`); verificar ou construir o filtro de alucinação. — Refs: FR-003-09, FR-003-12, FR-003-13, AC-003-05
- [x] **T-014** [P] **(v1.1+)** Provedores `openai`, `groq`, `openai_compat` (multipart, divisão > 20 MB, timeouts). O Handy não tem STT em nuvem. Adiada: na v1 só existe STT local (ADR-0002). — Refs: FR-003-14..16, AC-003-07 _**Cancelada** em 2026-12-24 ([ADR-0007](../docs/adr/0007-sem-nuvem-e-sem-notion.md))._
- [x] **T-015** [P] **Adaptar** gerenciador de modelos (`managers/model.rs`, `catalog/`: download retomável + SHA-256 já existem): verificar detecção de hardware, importar/excluir e espaço em disco. — Refs: FR-003-05..08, AC-003-01, AC-003-08, FR-011-24
- [x] **T-016** [P] **Migrar** segredos: hoje o Handy guarda `post_process_api_keys` em texto puro no `settings.json`. Mover para o cofre do SO (`keyring`), com `secret_set`/`secret_clear`, e remover as chaves do JSON na migração. Na v1 cobre a chave do LLM BYOK (T-050, resumo de reunião). Passa por `ecc:security-reviewer`. Pré-requisito da v1. — Refs: FR-011-01..05, AC-011-01
- [ ] **T-017** **(v1.1+)** Baseline de WER/latência com a skill `benchmark` sobre os fixtures WAV da T-009. — Refs: NFR-003-02

### Atalhos e sessão

- [x] **T-020** **Adaptar** hook de teclado (`handy-keys` numa thread dedicada, fallback Tauri): verificar watchdog e callback < 1 ms. — Refs: NFR-002-01, NFR-002-03
- [x] **T-021** **Estender** matcher (`shortcut/`): combos só de modificadores e cancelamento dinâmico já existem. Faltam promoção de modo por prefixo, duplo toque, supressão e menu mask key. — Refs: FR-002-01..08, AC-002-01..08
- [x] **T-022** **Estender** `transcription_coordinator.rs` (`Idle/Recording/Processing` + toque pendente) para a máquina completa (`Arming`, `Transcribing`, `Inserting`…), fila FIFO de N sessões (N = 5 pendentes, padrão), limite de duração (padrão 5 min, configurável 1–20 no Avançado), preservação de áudio e comando "enviar" (partir de `auto_submit`). — Refs: FR-002-09..19, AC-002-09..11

### Inserção

- [x] **T-030** **Adaptar** inserção `paste` (`paste_tx/windows.rs` já faz snapshot multi-formato, exclusão do histórico/nuvem do clipboard e restauração condicionada a `GetClipboardSequenceNumber`): verificar a espera de liberação de modificadores (FR-005-01) e os AC. — Refs: FR-005-01..04, AC-005-01..04, AC-005-08
- [x] **T-031** [P] **Estender** métodos: Ctrl+V, Shift+Insert, Ctrl+Shift+V, digitação direta (`enigo`) e nenhum já existem. Faltam `auto` (que passa a ser o **padrão**, ADR-0002), detecção de janela elevada (UIPI) → `clipboard_only` com aviso, `newline_mode` e registro do resultado. — Refs: FR-005-05..11, AC-005-05, AC-005-07
- [ ] **T-032** **(v1.1+)** Matriz de apps automatizada (AC-005-06) com `windows-desktop-e2e`. Na v1, a cobertura é o checklist de smoke manual entregue no fim do loop. Depende de: T-009.

### Pipeline mínimo

- [x] **T-035** **Estender** pipeline com as etapas 1, 2 e 4 (vocab) + limpeza determinística `light`, partindo de `custom_words` e da remoção de vícios em `audio_toolkit/text.rs`, num módulo `pipeline/` puro. A `light` remove muletas pt-BR ("né", "tipo", "aí", "ahn/ééé", "então assim", repetições imediatas) e corrige pontuação/capitalização; a lista é editável na tela Dicionário (T-044). — Refs: FR-004-01..03, FR-004-08, FR-004-12, AC-004-01, AC-004-10

### UI

- [x] **T-040** **Estender** `overlay.rs` + `src/overlay/` para a Flow Bar. Já existem: não-focável, topmost reaplicado, transparente, níveis e botão cancelar. Faltam: click-through na área transparente, hover com 2 botões (Ditar + Notetaker, F009 — o botão de reunião já existe na v1) e tooltip de atalho, estados da F001, posição inferior-centro (padrão). Depende de: T-008. — Refs: FR-001-01..06, NFR-001-01..05, AC-001-01..03, AC-001-07..08
- [ ] **T-041** [P] **(v2 — adiada por decisão do usuário em 2026-10-03)** Flow Bar: menu de clique direito, arrastar/encaixar, multi-monitor, visibilidade, tela cheia, soneca (15/30/60 min), sons (ligados por padrão, desativáveis). — Refs: FR-001-07..13, AC-001-04..06 _Parcial (2026-12-03): visibilidade, monitor seguido, borda, tela cheia e soneca já existem nas settings (FR-001-07..11) e a T-115 expôs visibilidade/posição na UI; faltam menu de clique direito e arrastar/encaixar (sons não conferidos)._
- [x] **T-042** [P] **Estender** Hub + Início/Histórico: a lista de histórico existe. Faltam FTS5, filtros, detalhe com diff, estatísticas e o layout da T-008. — Refs: FR-010-01..06, AC-010-03
- [x] **T-043** [P] Modelos & Provedores — **só modelos locais na v1** (listar, baixar, importar, excluir, selecionar para ditado/reunião). Adicionar/testar provedores em nuvem volta na v1.1+ com a T-014. — Refs: FR-003-01..04, AC-003-01, AC-003-08
- [ ] **T-044** [P] **UI implementada; aceitação manual com o usuário.** Configurações (Geral com captura de atalho e medidor de mic; Sistema; Privacidade; Avançado — inclui limite de gravação e tamanho da fila de sessões) + Dicionário (vocab + lista editável de muletas da limpeza `light`, T-035), reorganizando as telas herdadas conforme a F010. — Refs: FR-010-07..10, FR-010-12, FR-002-02..03, FR-004-12
- [ ] **T-045** **Adaptar** onboarding herdado: manter a escolha de modelo local e a opção de reabrir. Sem campo de prática, por decisão do usuário em 2026-10-03. Na etapa de transcrição, o usuário **escolhe o modelo local**; `large-v3-turbo` é o default recomendado (a detecção de hardware informa o rótulo, não impõe). Sem opção de nuvem na v1. — Refs: FR-010-16..17, FR-003-05, AC-010-01..02
- [ ] **T-046** **Transparência e exclusão unificada de dados.** Ditado local, bloqueio offline na bandeja e controles de retenção já existem. Restam a explicação "O que é enviado", "Apagar todos os dados" (inclui áudio de sessões falhas, T-022) e aceitação do bloqueio offline. Não inclui tornar assistente/resumos locais; o router atual bloqueia todos os LLMs em modo offline, inclusive localhost. — Refs: FR-011-06..13, AC-011-02, AC-011-04, AC-011-06

### Release

- [ ] **T-049** **Parcial — falta só a assinatura de código.** _Entregue: `release.yml` disparado manualmente, updater com chave e endpoint próprios e fallback portátil para o nosso repo (`1c6c43e`, `8ab4844`, `b433023`), já usado nas releases 1.0.x. Falta: certificado de assinatura Windows/Apple._ Texto original: **Adaptar** pipeline de release do Handy (`build.yml`/`release.yml`: NSIS, assinatura das DLLs, updater) com certificado, chave do updater e endpoint próprios. Na v1, o release é `bun run tauri build` local sem assinatura/updater (ADR-0002). Herdado da T-001: preencher `plugins.updater` (`pubkey`/`endpoints`) e voltar `createUpdaterArtifacts` para `true` no `tauri.conf.json`, o que reativa o updater via `updater_policy.rs` (remover o teste `shipped_config_has_no_channel_until_t049`); apontar `PORTABLE_RELEASES_URL` (`portableInstaller.ts`) para as nossas releases; trocar a versão 0.9.7 herdada; revisar nos workflows a assinatura Azure do Handy e os downloads de `blob.handy.computer`. — Refs: FR-011-25, FR-010-19

## Fase 2 — Texto inteligente (v1.1+)

> Fora do escopo v1 (ADR-0002), exceto a T-050, promovida para a Fase 3 por ser pré-requisito do resumo de reunião.

- [ ] **T-051** **(v1.1+)** **Estender** o pós-processamento herdado para a limpeza por LLM: prompts versionados, níveis, backtrack, salvaguardas, timeout/fallback. — Refs: FR-004-11..16, AC-004-01..04, AC-004-06, AC-004-09
- [ ] **T-052** [P] **(v1.1+)** Snippets + tela. — Refs: FR-004-04..07, AC-004-05
- [ ] **T-053** [P] **(v1.1+)** Dicionário com substituições + tela. — Refs: FR-004-09
- [ ] **T-054** [P] **(v1.1+)** Perfis de app/estilos + tela. — Refs: FR-004-17..20, AC-004-07..08
- [ ] **T-055** **(v1.1+)** Evals de prompts (limpeza e comando) com a skill `eval-harness`. — Refs: NFR-004-02, FR-006-13
- [ ] **T-056** **(v1.1+)** Command Mode: captura de seleção, prompt, substituir/gerar. — Refs: FR-006-01..11, AC-006-01..05
- [ ] **T-057** **Notas por voz (1.0.6).** Atalho, gravação que vira nota, página no Hub no estilo do Notas da Apple: grupos por dia, data no topo, busca, salvamento automático, fixar, excluir com desfazer. — Refs: FR-007-01, 02, 04..08, 12..15; AC-007-01..06

## Fase 3 — Reuniões (v1)

- [x] **T-050** **Estender** `llm_client.rs` (OpenAI-compatível + Anthropic já existem) para o trait `LlmProvider`; teste de conexão; roteamento conforme `cost-aware-llm-pipeline`. **Na v1 serve só ao resumo de reunião (BYOK)**: sem chave configurada, transcrição e notas funcionam e o resumo fica desabilitado (FR-009-21). Depende de: T-016. — Refs: [contracts §3–4](architecture/contracts.md#3-llmprovider), FR-009-17..21

- [x] **T-060** Monitor de uso do microfone (registro ConsentStore) + snapshots de janelas. — Refs: FR-008-01 _S1 do Windows migrado para sessões WASAPI de captura na T-119: o ConsentStore deixou de ser atualizado no Windows 11 26H2._
- [x] **T-061** Detector (regras, debounce, memória de título, fim de reunião). Regras embutidas na v1: **Zoom, Teams, Meet (navegador), Webex**; demais apps da F008 ficam como regras v1.1+. — Refs: FR-008-02..06, FR-008-13..14
- [x] **T-062** Toast não-ativável (compacto/expandido, ▾, recolher). — Refs: FR-008-07..12, AC-008-01..03, AC-008-07
- [x] **T-063** Captura loopback + troca de dispositivo + gravação em blocos + recuperação. — Refs: FR-009-03..05, AC-009-04..05
- [x] **T-064** Sessão de reunião: iniciar/pausar/parar, limites, check-in, indicador, consentimento. — Refs: FR-009-01..02, FR-009-06..09, AC-009-08
- [x] **T-065** Transcrição ao vivo por trilha + coexistência com ditado. — Refs: FR-009-10, FR-009-15, AC-009-03
- [x] **T-066** Janela da reunião (Minhas notas, Transcrição, Resumo). — Refs: FR-009-12..14, AC-009-02
- [x] **T-067** Pós-processamento: resumo, map-reduce, título, regenerar. — Refs: FR-009-16..22, AC-009-01, AC-009-06
- [x] **T-068** [P] Copiar como Markdown + lista/busca de reuniões. — Refs: FR-009-23, FR-009-25, AC-009-07 _(UI refeita no redesign Papel & Anil, etapa 4: FR-009-29/FR-010-26.)_
- [x] **T-069** Auto-start/auto-stop + **roteiro manual parcial** dos apps de reunião (Zoom, Teams, Meet, Webex) — o que não dá para automatizar vira checklist de smoke entregue no fim do loop. — Refs: AC-008-04..06, AC-008-08

## Fase 4 — v1.1+ (pós-v1)

- [x] **T-080** [P] **(v1.1+)** **Adaptar** Parakeet local (já vem do Handy via `transcribe-rs`/ONNX): verificar pt-BR e expor atrás do `SttProvider`. Pode ser antecipada. — Refs: F003 _Entregue na prática pela T-109 e pela T-118: Parakeet TDT 0.6B v3 é o modelo padrão do onboarding em pt-BR (`SETUP_MODEL_SLUG`)._
- [ ] **T-081** [P] **(v1.1+)** **Adaptar** whisper com Vulkan (herdado: `transcribe-cpp` com backends dinâmicos no x86*64, dispositivo `Auto` com fallback para CPU): verificar o fallback automático, o log e o rótulo na UI. — Refs: FR-003-10 \_Parcial: backend Vulkan carregado por padrão e selo GPU por modelo (T-111/T-112); falta verificar o fallback automático para CPU e o rótulo na UI.*
- [ ] **T-082** [P] Diarização da trilha `system` + deduplicação de eco. — Refs: FR-003-19, FR-009-11
- [x] **T-083** [P] Provedor Deepgram. — Refs: F003 _**Cancelada** em 2026-12-24 ([ADR-0007](../docs/adr/0007-sem-nuvem-e-sem-notion.md))._
- [ ] **T-084** Port macOS e Linux (validar build, atalhos, colagem e overlay; o código herdado já compila nas duas plataformas). Herdado da T-001: validar o empacotamento Nix renomeado (`flake.nix`, `nix/`, cache `handy-computer` no `nix-check.yml`) e trocar o link de ajuda do Secure Input no macOS (`SecureInputWarning.tsx`, hoje na documentação do Handy).
- [ ] **T-085** Auditoria de acessibilidade (`accessibility`) e latência (`latency-critical-systems`, `benchmark`).

## Fase 5 — Assistente por voz (v1.1+, antecipável)

Spec: [F012](features/012-voice-assistant/spec.md). Chat completo no Hub fica
fora; contexto de reunião é P2.

- [x] **T-090** Providers `cli_agent` no router do `LlmProvider` (T-050): adaptadores Codex (`codex exec`), Claude Code (`claude -p`), Devin (headless) e Cursor (`cursor-agent -p`) por subprocesso com argv direto (sem shell), detecção no `PATH`, timeout/cancel e ambiente sanitizado. Autenticação = sessão do CLI (assinatura), sem keyring. Serve ao resumo de reunião e ao assistente. Passa por `ecc:security-reviewer`. — Refs: FR-012-01..05, NFR-012-02
  - **Implementação e aceitação do escopo concluídas em 2026-10-03**: Codex/Claude estáveis; Cursor/Devin experimentais com opt-in explícito, conforme FR-012-01. Configuração acessível para agentes ausentes, execução Windows nativa sem shell, isolamento de hooks/MCP/configuração, argumentos restritos e cancelamento da árvore. 957 testes Rust e três chamadas/processos reais de aceitação passaram; cobertura CLI e UI acima de 80% nos critérios medidos; revisão independente aprovada. **Commit autorizado pelo usuário em 2026-10-03**, mantendo registrada a falha anterior da catraca global de dívida herdada fora deste escopo; não houve aumento causado pela T-090. Validação manual do app fica com o usuário. Evidências e limites: [T-090](../docs/design/t090-validation.md).
- [x] **T-091** Overlay do assistente: binding `assistant` (atalho global configurável, sem botão na Flow Bar), painel `topmost` com transcrição ao vivo em bolha pendente e compositor de teclado; envio digitado por `Enter`/botão e envio por voz ao parar o ditado, resposta em Markdown, `thinking` cancelável e multi-turn na sessão. Redesign Vidro & Anil aprovado em 2026-10-02; validação complementar abaixo. Depende de: T-090. — Refs: FR-012-10..15, FR-012-17..18, NFR-012-01, NFR-012-03
- [x] **T-092** [P] Painel arrastável/fixável: arrastar pela área de título, posição persistida e restaurada, toggle Fixar na borda com arrasto liberado e encaixe ao soltar, topmost, limites de monitor e fallback para o primário. Depende de: T-091. — Refs: FR-012-16, AC-012-04

- [ ] **T-093** **Estender — ditado traduzido por comando: implementado, aceitação nativa pendente.** Ação/atalho `transcribe_translate` com tradução local para inglês restrita à sessão, modelo próprio opcional, validação de capacidade/disponibilidade e download explícito em Transcrição → Idiomas. Preferências e ditado comum preservados; sem fallback para nuvem. Destino/cancelamento verificados nos pontos de inserção e clipboard restaurado ao abortar. Reunião ativa, carga concorrente e scripts externos geram orientação localizada no toast não ativante. Versão e acionamento por voz continuam em aberto; independente da T-056. Planejamento: [T-093](../docs/design/t093-orchestration.md). Checks e limites: [validação](../docs/design/t093-validation.md). Checkbox aberto até smoke de tradução, atalho, foco e clipboard no app nativo.

### Validação complementar — Vidro & Anil (2026-10-02)

Relatório: [implementação e validação](../docs/design/assistant-validation.md). Os checks históricos T-091/T-092 não significam que todas as verificações deste redesign terminaram.

- [x] Interface aprovada, campo de texto, traduções e proteções de concorrência implementados.
- [x] 24 testes focados do assistente, 947 testes Rust, checks frontend, Clippy e cobertura frontend mínima de 80% passaram.
- [x] Smoke no backend real de digitação, nova conversa, pin e fechar; moldura externa removida.
- [x] Corrigir e testar ocultação Windows de janela aberta por posicionamento nativo.
- [ ] Registrar execução integral dos 192 testes sem falhas após a correção; últimos dois prints com falha passaram isoladamente.
- [ ] Confirmar primeiro clique físico após perda de foco.
- [ ] Demonstrar cobertura mínima dos novos caminhos nativos Rust.
- [ ] Concluir revisão final TypeScript e confirmação Rust após a última correção; agentes interrompidos por limite de uso.
- [ ] Validar envio/resposta real, ditado real e cancelamento durante conversa.
- [ ] Commit final do redesign, após concluir as verificações pendentes.

---

## Fase 6 — Conectores (F013, proposta v1.1+)

Especificação solicitada em 2026-10-05. **Status em 2026-12-03:** a etapa 1 foi implementada (`3d8bbae` e correções `717a6ae`, `f122ecb`, `1420200`) e a etapa 2 foi entregue só para o Azure DevOps (`07aea7c`); faltam o Notion na etapa 2, a T-104 e os checkpoints da T-100. Documentos: [F013](features/013-connectors/spec.md), [pesquisa](features/013-connectors/research.md), [plano](features/013-connectors/plan.md), [ADR-0004 proposto](../docs/adr/0004-conectores-e-mcp-independentes-do-provider.md). Tarefas dependem das decisões de escopo/distribuição e dos gates descritos no plano.

### Etapa 1 — Instalar/disponibilizar e configurar MCPs

Jornada confirmada em [notetaker.md](features/013-connectors/notetaker.md); OAuth e persistência em [oauth.md](features/013-connectors/oauth.md). Conexões/defaults e MCP de leitura devem funcionar antes da etapa 2.

- [x] **T-094** **Estender — fundação e spike OAuth/MCP.** Registrar escopo/release; validar callback desktop Notion, cliente OAuth/MCP, variante Azure Entra, cofre/refresh, SDK/licenças, offline/política e empacotamento. Atualizar constituição/F011/F012/contratos conforme decisão aceita. Depende de: T-016, T-050. — Refs: FR-013-01..06,20,23,24; AC-013-01,02,05..07,17..21. _Entregue em `3d8bbae` (OAuth PKCE sem segredo, cofre do SO com rotação, allowlist por página/projeto)._
- [x] **T-095** **Estender — conexão Notion MCP OAuth.** Login/registro/callback, persistência/refresh, identidade, páginas/destinos e leitura limitada. Criação de subpágina/append tipado é habilitada somente na etapa 2, com aprovação. Depende de: T-094. — Refs: FR-013-02,04..07,24,27; AC-013-01,05,15,17..21,23. _Conexão e leitura entregues em `3d8bbae`; a escrita é da etapa 2 (T-097/T-098)._
- [x] **T-096** **Estender — conexão Azure OAuth e adapter.** Entra desktop sem segredo global, projetos/equipes e leitura/work schema; catálogo de backlog/áreas/iterações e pais. Criação/updates/relação pai tipados só na etapa 2 com revisão. Depende de: T-094. — Refs: FR-013-03..06,08,13,24..26,29; AC-013-02,05,09,15,17..22,24,25. _Entregue em `3d8bbae` + `1420200` (catálogo real; redirects GET só dentro de dev.azure.com/visualstudio.com)._
- [x] **T-101** **Estender — configurações/diagnóstico MCP.** UI conectar/reconectar/desconectar, estados OAuth, serviço remoto adicionado versus bridge local instalado, versão/teste de leitura e en/pt-BR. Depende de: T-095, T-096. — Refs: FR-013-19,21..24; AC-013-12,17..21. _Entregue em `3d8bbae` (ConnectorSettings/McpClientSettings, en+pt-BR); card simplificado em `f122ecb`._
- [x] ~~**T-102** destinos padrão e seletores~~ **Descartada em `f122ecb`:** os destinos padrão geravam chamadas de catálogo frágeis; tipo e destino passaram a ser propostos e resolvidos no contexto de cada proposta (backend mantém `catalog`/`save_defaults`).
- [x] **T-099** **Fachada MCP na etapa 1.** Instalação/distribuição, IPC/pareamento e leitura allowlisted, config sem segredo e aceite Codex externo. Preparar extensão de tools de proposta/status para etapa 2; não anunciar ferramentas mutantes antes desse gate. Depende de: T-094..096, T-101, T-102. — Refs: FR-013-15..20,23,24; AC-013-05..07,20,21 e parte de leitura de AC-013-11; proposta/status/ownership de AC-013-11,16 somente na etapa 2. Não habilita automaticamente MCP pessoal no CLI interno. _Entregue em `3d8bbae` (bridge MCP local somente-leitura e pareado: `connector_mcp/`)._

### Etapa 2 — Ações no resumo do Notetaker e consulta pelo assistente

Iniciar após checkpoint autenticado da etapa 1 (T-100); não exige concluir os critérios de escrita antes desse checkpoint.

- [x] **T-104** **Estender — consulta somente-leitura pelo assistente.** Comando explícito na UI do assistente para consultar conexão permitida (work items/sprints/wikis Azure, páginas Notion); backend executa leitura allowlisted e injeta contexto limitado rotulado como não confiável, com links de origem; funciona por injeção com Codex/BYOK sem tool calling. Nenhuma capability de escrita existe nesse caminho; prompts pedindo criação orientam a revisão da reunião. Depende de: gate etapa 1 (T-100). — Refs: FR-013-06,20,32,33; AC-013-29,30. _Só planejada (`b40c783`); nenhum código no assistente ainda._ _**Cancelada** em 2026-12-24 ([ADR-0007](../docs/adr/0007-sem-nuvem-e-sem-notion.md))._
- [x] **T-097** **Estender — propostas e publicação confirmada.** Resumo atual como origem; criação manual e sugestões estruturadas Codex/BYOK de Task/Feature/item de backlog e destinos candidatos; aprovação com defaults resolvidos, journal, hierarquia, reconciliação e cancelamento. Depende de: gate etapa 1, T-090, T-099, T-102. — Refs: FR-013-09..14,17,18,20,22,23,26..31; AC-013-03,04,08..10,13,14,22..28. _Azure DevOps entregue em `07aea7c`; **falta o Notion**._ _Fechada em 2026-12-24: a parte do Notion foi encerrada ([ADR-0007](../docs/adr/0007-sem-nuvem-e-sem-notion.md))._
- [x] **T-098** **Estender — ações no resumo e revisão.** Aba Resumo e detalhe do Hub com Enviar ao Notion, Criar item Azure e Sugerir itens IA; seleção página/modo, cartões, projeto/backlog/tipo/pai/sprint editáveis, revisão por item e estados localizados. Depende de: T-097, T-101, T-102. — Refs: FR-013-09,11,12,14,21,22,26..31; AC-013-04,12,14,22..28. _Azure DevOps entregue em `07aea7c`; **falta o Notion**._ _Fechada em 2026-12-24: a parte do Notion foi encerrada ([ADR-0007](../docs/adr/0007-sem-nuvem-e-sem-notion.md))._
- [x] **T-103** **Estender — vínculo reunião ↔ recurso remoto.** Persistir página/item/link por reunião/versão/operação; diferenciar vincular e publicar; resumo regenerado não duplica nem sincroniza; referências visíveis após reinício e isolamento por meeting*id. Depende de: T-097. — Refs: FR-013-27,30,31; AC-013-23,26,27. \_Azure DevOps entregue em `07aea7c`; **falta o Notion**.* _Fechada em 2026-12-24: a parte do Notion foi encerrada ([ADR-0007](../docs/adr/0007-sem-nuvem-e-sem-notion.md))._
- [ ] **T-100** **Validar — dois checkpoints.** Primeiro validar etapa 1 após T-099 (OAuth/refresh, defaults, diagnóstico/leitura e MCP real). Depois validar etapa 2 após T-098/T-103/T-104 (Notion/pai/sprint/backlog, IA manual/Codex/BYOK, offline/revogação, conflitos/duplicação/vínculos, consulta pelo assistente sem escrita). ECC, TDD/cobertura >=80%, revisão segurança/Rust/React e smoke Windows autenticado. Checkbox só fecha após ambos; gate etapa 1 registrado separadamente. — Refs: AC-013-01..28, NFR-013-01..05. Evidências futuras: `docs/design/t100-connectors-validation.md`. _Desde 2026-12-24, só Azure DevOps._

### Paridade macOS — ditado e reunião (T-105..T-110)

Solicitado em sessão de usuário no MacBook (2026): origem ausente no histórico, NoteTaker capturando só o microfone e sem transcrição, volume de feedback em 100%, e recomendação do Parakeet TDT 0.6B v3 para pt-BR.

- [x] **T-108** **Volume de feedback começa em 10%.** `default_audio_feedback_volume()` → `0.1`, schema v3→v4 migra `1.0` persistido para `0.1` (idempotente: `1.0` explícito na versão atual é preservado), fallback do `VolumeSlider` alinhado. 41 testes de settings passaram.
- [ ] **T-109** **Onboarding recomenda Parakeet TDT 0.6B v3 apenas em pt-BR.** Ordenação locale-aware das picks (`onboardingPicks`); demais idiomas mantêm Whisper Turbo + Parakeet Unified EN. Implementado; smoke visual pendente. — Refs: F003.
- [ ] **T-105** **Origem do ditado no macOS — implementado, smoke pendente.** `NSWorkspace.frontmostApplication` (`dictation_origin/mac.rs`) sem permissão de Acessibilidade; `exe_name` = bundle (`Safari.app`), `app_name` = `localizedName`, `exe_path` = `.app` sanitizado. Ícone do histórico via `NSWorkspace.iconForFile` → `NSBitmapImageRep` → PNG 64px (`app_icon/mac.rs`, `Extraction::FoundPng`); `is_safe_icon_source_path` aceita `.app`. Teste real `extracts_real_icon_from_finder` passa; falta smoke do histórico no app rodando. — Refs: F002, F010.
- [ ] **T-106** **Loopback de áudio do sistema no macOS via ScreenCaptureKit — implementado, smoke pendente.** `SckLoopbackBackend` (`loopback/mac.rs`) atrás do `LoopbackBackend` existente: `SCStream` com `capturesAudio`/`excludesCurrentProcessAudio`, 48 kHz/2ch, filtro incluindo todos os apps do display; handler `define_class!` implementa `SCStreamOutput`+`SCStreamDelegate`; preflight `CGPreflightScreenCaptureAccess` com mensagem de permissão clara via `OpenFailed`; `NSScreenCaptureUsageDescription` no Info.plist. Endpoint virtual constante (SCK é system-wide, sem gap em troca de saída). Probe `TRANSCREVE_PROBE_SCK=1 cargo test sck_probe` validou o caminho de permissão. Windows WASAPI intocado. — Refs: F008, F009.
- [ ] **T-107** **"Não transcreve nada" no NoteTaker macOS — causa raiz: trilha system indisponível.** O `open` do cpal/WASAPI falhava sempre no macOS → `TrackUnavailable` → só o mic era transcrito ("só reconhece eu"); o aviso já existe via `machine.track_unavailable`. Resolvido por T-106; validação de smoke real (reunião com SCK + permissão) pendente. — Refs: F009.
- [x] **T-110** _(P1, opcional)_ **Detecção automática de reunião no macOS.** S1 via `kAudioHardwarePropertyProcessObjectList` (macOS 14+) e S2 via `CGWindowList`/Accessibility; consent store e toast automático. Não bloqueia T-105..T-107 — NoteTaker manual já cobre o caso relatado. _Entregue pela T-117 (hotfix 1.0.0)._ — Refs: F008.

### Aceleração GPU e recomendação por hardware (T-111..T-113)

Solicitado em sessão de usuário no MacBook M3: modelos com caminho de GPU não devem rodar CPU-bound onde houver EP compatível, a recomendação deve considerar o hardware real, e o atalho com o modelo descarregado precisa de feedback visual.

- [x] **T-111** **ONNX GPU-bound por plataforma: CoreML no macOS + DirectML no Windows x64.** `transcribe-rs` passa a compilar `ort-coreml` (target macOS) e `ort-directml` (target windows-x86_64) — ambos os EPs já vêm nos binários ORT que o CI baixa, custo ~0. `OrtAcceleratorSetting::CoreMl` na settings/bindings; `default_ort_accelerator()` → `DirectMl` no Windows x64 (Auto upstream exclui DML por serializar sessões) e `Auto` no macOS (a cadeia Auto do transcribe-rs já inclui CoreML). CPU continua fallback e opção explícita. — Refs: F003.
- [x] **T-112** **Badge "GPU" por modelo, ciente do host.** `ModelSuitabilityEntry.gpu_accelerated`: transcribe.cpp → GPU enumerada (Metal/Vulkan); ONNX → EP de GPU compilado (`ort_gpu_accelerator` no `HardwareReport`, via `OrtAccelerator::available()`). Badge na tabela de modelos e nos cards do onboarding, ao lado do selo de adequação existente. i18n en/pt-BR. — Refs: F003, FR-003-05.
- [x] **T-113** **Face "Carregando o modelo" na Flow Bar.** Quando o atalho dispara com o motor descarregado (idle unload/1º uso), o overlay mostra spinner + rótulo visível até `model-state-changed` reportar terminal (`loading_completed`/`loading_failed`/`unloaded`); captura já grava e a transcrição espera o load — nada se perde. `modelLoading` via `commands.isModelLoading` no `show-overlay` + listener; `loading_started` só aciona a face com sessão ativa (`windowActiveRef`). Nova `FlowbarView`/`OverlayHint` "loading-model" + testes. — Refs: F001, F002.
- [x] **T-114** **"Nada ouvido" no 1º atalho após idle-unload.** Causa raiz (reproduzida no app instalado): `start_with_epoch` disparava o load do modelo e em seguida abria o mic na mesma thread do coordinator — `mic stream init` (resolve+VAD+open cpal) disputava CPU com o load e demorava ~2.5s a frio, então áudio falado nesse intervalo nunca entrava no ring; um release enfileirado atrás do start classificava `captured<300ms` como "nada ouvido". Fix: `stage_model_load_for` marca `is_loading` sem rodar o load (stream/inference já esperam), `try_start_recording` abre o mic com CPU limpa, e só então o job de load é disparado; `is_model_loading` passa a ler a flag real; `warmup_capture_path` pré-aquece VAD+device no startup; filtro de target `enigo` (<Warn) no log de arquivo/webview para parar o flood que rotacionava os logs úteis. — Refs: F001, F002, FR-002-14.

### Flow Bar: visibilidade, atalho do Notetaker, toggles e limpeza (T-115)

Solicitado em sessão de usuário no MacBook (2026): a fenda da Flow Bar atrapalha em repouso e não acompanha direito o monitor em foco; faltava atalho global para o Notetaker; o botão "Notas" do hover card abria o Hub sem destino (F007 é v0.2); e faltavam apagar-em-lote no histórico e apagar-só-áudio de reunião.

- [x] **T-115** **Flow Bar — controles de visibilidade/posição/botões + atalho de reunião + limpeza de dados.** UI em Sistema → Flow Bar: `flowbar_visibility` (sempre / só durante gravação / nunca — com `during_recording` a pílula continua aparecendo nas sessões; com `never` o feedback fica no ícone da bandeja), `flowbar_follow` e `flowbar_position_edge` já existentes no backend finalmente expostos; toggles `flowbar_show_notetaker` (default on) e `flowbar_show_notes` (default off até a F007). Atalho global `meeting_toggle` (`ctrl+alt+m`, editável em Atalhos) → `MeetingToggleAction` reusa `toggle_meeting_from_surface`. `meeting_delete_audio` apaga só `audio/meetings/<id>` e zera `audio_dir` (mesmas guardas do `meeting_delete`: UUID canônico, reunião viva, `processing`); botão "Apagar áudio" no detalhe do Notetaker. `delete_history_entries(ids)` + modo de seleção múltipla na Home ("Apagar selecionadas"). Overlay reage a `settings-changed` e esconde botões via `resolveHoverActions`. Commands `change_flowbar_{visibility,follow,edge,show_notetaker,show_notes}_setting` aplicam presença/posição na hora e emitem `settings-changed`. i18n en/pt-BR; testes Rust (guardas, defaults, merge de binding) e bun (flowbarView, homeView, locales). — Refs: F001 (FR-001-09/10), F002, F009, F010.

### Hotfix 1.0.0 — detecção de reunião no macOS (T-117) e pendência 1.1.0 (T-116)

Solicitado em sessão de usuário: no macOS o toast "Reunião reconhecida" nunca aparecia e a gravação automática não iniciava — a detecção era Windows-only (ConsentStore + `EnumWindows`, monitor só spawnado em `cfg(windows)`). Fica para a 1.1.0 o instalador embutido de Codex/Claude CLI com aviso de assinatura existente.

- [ ] **T-116** **Instalação embutida de Codex/Claude CLI (v1.1.0).** Instalar/atualizar os CLIs por dentro do próprio app, com fluxo de setup que reconhece assinatura existente do Codex ou do Claude (aviso + reaproveitamento em vez de exigir chave nova). Escopo adiado da 1.0.0 a pedido do usuário. — Refs: conectores CLI (`src-tauri/src/llm/cli_agent.rs`).
- [x] **T-117** **S1/S2 de detecção de reunião no macOS.** Causa raiz: `meeting::consent`, `meeting::window_snapshot` e o spawn do monitor em `meeting::start` existiam só para Windows. Novos `MacMicUsageSource` (S1: `kAudioHardwarePropertyProcessObjectList` + `kAudioProcessPropertyIsRunningInput`/`PID` → `NSRunningApplication.bundleURL` → `.app` mais externo, normalizando helpers aninhados como `Chrome Helper (Renderer)`; processos fora de bundle — `com.apple.WebKit.GPU` faz o áudio de chamadas do Safari — atribuídos ao app responsável via `responsibility_get_pid_responsible_for_pid`; degrada para "sem detecção" em macOS <14.2) e `MacWindowSource` (S2: `CGWindowListCopyWindowInfo`, camada 0, pid→`.app`; títulos dependem de Screen Recording — quando há mic ativo com títulos bloqueados o monitor chama `CGRequestScreenCaptureAccess` uma vez por run em vez de falhar em silêncio). `meeting::start` spawna o monitor no macOS; `run`/`emit_detector_outputs`/`load_rules`/`open_rules_conn` passam a `cfg(any(windows, macos))`. `BROWSER_EXES` cobre os nomes de bundle (`Google Chrome.app`, `Safari.app`, …); migration 18 semeia as regras `builtin-mac-*` (`zoom.us.app`, `Microsoft Teams.app`, Meet em Safari/Chrome/Edge/Firefox/Brave/Arc, `Webex.app`); **migration 19** atualiza o padrão de título do Meet para `^Meet\s*[-:]|meet\.google\.com` (Google mudou `Meet - <code>` → `Meet: <code>` — afetava Windows também). Testes: `outermost_app`, `path_file_name` de `.app`, classificação `.app` (exe-only Zoom, Meet com título colon/dash, Safari é navegador) e o seed de 22 regras. — Refs: F008.

### Onboarding zero-config no Windows (T-118)

Feedback de usuário (2026-10-14): no Windows, instalou e já tem de estar pronto — modelo baixado sem escolha, atalho e microfone verificados, e o Claude Code/Codex reconhecido para os resumos (com aviso quando não houver). Design aprovado em `docs/design/proposta-onboarding-windows.html`.

- [x] **T-118** **Tela "Preparando o Transcreve.ai" (Windows).** `SetupOnboarding` substitui a lista de modelos no Windows (FR-010-16a): teste de microfone (`start_microphone_test`/`stop_microphone_test`, stream cpal próprio em thread dedicada, pico → medidor dB em `onboarding://mic-level`, 30 s máx.), download/ativação automáticos do Parakeet V3 GGUF (`pickSetupModel`), teste do atalho (teclas acendem; bindings suspensos só se já registrados) e detecção de agente com adoção como provedor dos resumos (`agentToAdopt`, sem sobrescrever BYOK com chave). Sem agente: comando oficial copiável + guia, polling de 3 s, "Deixar para depois" e aviso `AgentReminderBanner` no Notetaker. Detecção do binário passa a olhar também o PATH persistido no registro e `~/.local/bin` (instalação feita com o app aberto). Testes: Rust (`normalized_level`, `expand_env_vars`), bun (`setupFlow`). A instalação embutida dos CLIs continua na T-116. — Refs: F010, F009, FR-012-02.

### Detecção de reunião no Windows 11 26H2 (T-119)

Relatado em 2026-12-03: no Windows o app parou de reconhecer reuniões (o toast nunca aparece).

- [ ] **T-119** **S1 do Windows via sessões WASAPI de captura.** Causa raiz: o Windows 11 26H2 (build 26300) parou de atualizar `CapabilityAccessManager\ConsentStore\microphone\*\LastUsedTimeStart/Stop` no registro — os valores congelaram na data da atualização (06/10/2026 nesta máquina) —, então o monitor nunca via o mic em uso. A mudança do macOS (T-117) não afetou o caminho do Windows. Novo `WasapiSessionSource` (`meeting/audio_sessions.rs`): enumera as sessões `Active` de todos os endpoints de captura (`IAudioSessionManager2`/`IAudioSessionControl2`), pid → exe; `msedgewebview2.exe` é atribuído ao ancestral não-WebView2 (Teams novo); `since_ms` = primeira vez que a sessão foi vista, esquecido quando some (AC-008-07). O leitor do ConsentStore foi removido. Testes: filtro de sessões, dedup, atribuição WebView2 (ciclo, órfão, caixa), `since_ms` estável. Smoke com Google Meet no Chrome em 2026-12-07: detectado e toast exibido. Falta: smoke com Teams e Zoom. — Refs: FR-008-01, F008.
- [ ] **T-120** **Toast de reunião: contagem de 30 s no ✕ e "Reunião detectada" no Notetaker.** O recolhimento passou de 60 s para 30 s; o ✕ fica sempre visível com um anel que se esvazia (pausa no hover e com o ▾ aberto) e substitui o timer rearmado a cada movimento do mouse. Recolhido sem resposta, o Notetaker mostra o cartão "Reunião detectada" (logo do app, "Iniciar Notetaker", dispensar), lido por `toast_pending_detection` ao montar e depois por `toast://state`; some quando a reunião termina, a gravação começa ou o usuário responde. ✕ manual continua dispensando (AC-008-07). Testes: `pending_detection` (Rust), `meetingCountdownRunning` e `detectedMeeting` (TS). Falta: aceitação manual com reunião real. — Refs: FR-008-10, AC-008-02, AC-008-07.

## Fase 7 — Espaços, arquivos e áudio do computador (proposta de 2026-12-24)

Aprovada pelo usuário em 2026-12-24. Exceção à paridade com o Wispr Flow: [ADR-0006](../docs/adr/0006-audio-do-computador-e-arquivos.md). Specs: [F014](features/014-dictation-spacing/spec.md), [F015](features/015-file-transcription/spec.md), [F016](features/016-live-captions/spec.md).

- [ ] **T-121** **Estender — espaço entre ditados seguidos.** Primeiro verificar se o hook sinaliza edição e clique do mouse sem guardar teclas; depois `insertion_spacing` com migração, função pura de decisão e aplicação no ponto de inserção. — Refs: FR-014-01..05; AC-014-01..05, 07
- [ ] **T-122** [P] **Estender — espaço após pontuação e emenda do streaming.** Etapa 1 do pipeline com tabela de exceções; separador no texto final do streaming; exemplos reais do usuário como testes. — Refs: FR-014-10..12; AC-014-06, 08
- [ ] **T-123** **Decodificador de arquivos.** Validar o adaptador Opus com o `symphonia` 0.5.5 nas três plataformas; leitura incremental, detecção por conteúdo, limites e arquivos corrompidos. Passa por `ecc:security-reviewer`. — Refs: FR-015-02, 03; NFR-015-02, 04; AC-015-02, 06
- [ ] **T-124** **Página Arquivos.** Fila, blocos com corte no silêncio, prioridade do ditado, progresso, cancelar, copiar e salvar, persistência e retenção. Depende de: T-122, T-123, T-129. — Refs: FR-015-01, 04..10; AC-015-01, 03..05, 07, 08
- [ ] **T-125** [P] **Portão da legenda e da tradução (medição).** Protótipo descartável: som do sistema → Nemotron (legenda) e → Canary 1B v2 (inglês → português); atraso, qualidade, memória de vídeo e captura no mudo. Resultado em `docs/relatorios/`. — Refs: F016, "Portão da tradução"; NFR-016-01, 03
- [ ] **T-126** **Sessão de legenda.** `caption_toggle`, captura só do sistema, streaming, descarte de atraso e convivência com ditado e Notetaker. Depende de: T-125. — Refs: FR-016-01..05, 20, 21; AC-016-02, 04..06
- [ ] **T-127** **Janela de legenda.** Sem foco, topo, linhas, tamanho, arrastar, indicador e avisos. Depende de: T-126. — Refs: FR-016-10..14; AC-016-01, 03, 05
- [ ] **T-128** **(v1.2)** **Legenda em português.** Só se a T-125 aprovar: idioma de destino no plano do motor, corte por pausa e seletor. Depende de: T-127. — Refs: FR-016-30..32; AC-016-07, 08
- [ ] **T-129** **Medição de qualidade.** Conjunto de ditados reais e trechos de reunião com referência; comparar o Parakeet v3 com o Parakeet Ultra e o Cohere Transcribe 2.0, depois vocabulário no Parakeet; blocos de 60 s contra cortes curtos, com e sem o resgate de idioma. Exige testar a atualização da `transcribe-cpp`. Áudios fora do git. Método e regra de decisão em [qualidade-transcricao.md](../docs/research/qualidade-transcricao.md). Não depende do ADR-0006 e vem antes da T-124. — Refs: F003, F009; FR-015-04

## Fase 8 — Lacunas achadas no levantamento (2026-12-24)

Itens que as specs pedem e que não tinham tarefa própria, ou cuja tarefa foi marcada como pronta sem estar completa. Detalhes em [levantamento-pendencias.md](../docs/research/levantamento-pendencias.md).

- [ ] **T-130** **Exigir HTTPS no provedor personalizado**, exceto para servidor local. Validar ao salvar e antes de enviar, para cobrir endereços já gravados. Passa por `ecc:security-reviewer`. — Refs: FR-011-06; AC-011-06
- [ ] **T-131** **Tela de configurações de reunião.** Ligar e desligar a detecção, listar e apagar regras por app, início e fim automáticos, duração máxima. Completa T-061, T-064 e T-069. — Refs: FR-008-15, FR-009-08
- [ ] **T-132** **CI verde.** Catraca de dívida, assinatura no build de teste do macOS e os dois testes de tela desatualizados (`flowbar.spec.ts`, `toast.spec.ts`). — Refs: ADR-0001
- [ ] **T-133** **Exclusão automática do áudio de reuniões**, com aviso antes de apagar gravações que já existem. — Refs: data-model.md
- [ ] **T-134** **Recuperar o atalho sozinho** quando o hook morrer de vez, e avisar o usuário se não conseguir. — Refs: F002
- [ ] **T-135** **Opções que existem sem tela ou sem efeito.** Ocultar em tela cheia (FR-001-11), duplo toque (T-021), repetir transcrição com outro modelo (AC-010-03), modelos de resumo (T-067), reabrir o onboarding (FR-010-17), método de inserção.
- [ ] **T-136** **Mais apps de reunião**: Slack, Discord, WhatsApp, Whereby e Jitsi. — Refs: F008

---

## Dependências (resumo)

```mermaid
flowchart LR
  T000 --> T001
  T001 --> T001a --> T002
  T001 --> T010 & T020 & T040 & T042
  T008 --> T040 & T042
  T009 --> T032
  T004 --> T022 & T042
  T010 --> T011 --> T022
  T012 --> T013 & T014
  T016 --> T014 & T050
  T020 --> T021 --> T022
  T022 --> T030 --> T031
  T022 --> T035
  T040 --> T041
  T043 --> T045
  T050 --> T051 & T056 & T067
  T060 --> T061 --> T062
  T063 --> T064 --> T065 --> T067
```
