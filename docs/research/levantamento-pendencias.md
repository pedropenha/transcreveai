# Levantamento de pendências do Transcreve.ai

Data: 2026-12-24. Código analisado: `integration/v1` em `859bef9`, versão 1.0.5.

As specs novas sem commit que estavam na pasta (F014, F015, F016 e ADR-0006) e as mudanças locais em `specs/tasks.md` são de outra sessão e ficaram de fora. Toda referência a `tasks.md` aqui é à versão do commit.

## Resumo

- **A v1 já está publicada.** A 1.0.5 saiu em 2026-12-09, com ditado, reuniões, assistente e Azure DevOps implementados. "Bloqueia a v1" abaixo significa: resolver antes da próxima versão estável (1.0.6), que fecharia a v1.
- **A 1.0.5 saiu sem instalador para Windows ARM64.** Essa parte da publicação falhou. Quem usa ARM também não recebe atualização. A correção já está em `integration/v1`, mas ainda não foi publicada.
- **Há uma falha de segurança contra a spec.** O provedor personalizado aceita endereço `http://` de qualquer servidor. A chave e o texto do usuário podem trafegar sem criptografia.
- **As reuniões não têm tela de configurações.** Quem escolhe "Nunca perguntar" ou "Sempre iniciar" no aviso não consegue desfazer. As tarefas correspondentes estão marcadas como prontas.
- **Faltam duas promessas de privacidade:** "Apagar todos os dados" e "O que é enviado" (T-046). A exclusão automática do áudio de reuniões, prevista na spec, também não existe.
- **A validação manual está quase toda por fazer.** O roteiro de reuniões tem 28 itens e nenhum marcado. A detecção corrigida só foi testada com o Meet.
- **O CI não está verde.** Falham a catraca de dívida técnica e o build de teste do macOS. Dois testes de tela estão desatualizados.
- **Não começaram:** transcrição na nuvem, limpeza por IA, snippets, substituições, estilos, modo comando e notas por voz. Todos estão planejados para a v1.1 ou depois.

## Situação por feature

Legenda: **pronta**, **parcial**, **não iniciada**, **divergente** (existe, mas diferente da spec). "Pronta" quer dizer pronta no código; a aceitação manual é indicada à parte.

| Feature                      | Situação               | O que existe                                                                                          | O que falta ou diverge                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------------------- | ---------------------- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F001 Flow Bar                | **Parcial**            | Barra, ações, visibilidade, posição e botões (T-040, T-113, T-115)                                    | "Ocultar em tela cheia" (FR-001-11) não tem efeito: a opção só aparece em [settings.rs:775](../../src-tauri/src/settings.rs#L775). A soneca é respeitada em [overlay.rs](../../src-tauri/src/overlay.rs#L96), mas nada a aciona. O restante da T-041 foi adiado para a v2                                                                                                                                  |
| F002 Atalhos e ditado        | **Divergente**         | Hook, matcher, fila de sessões, cancelamento, ditado traduzido                                        | Os atalhos padrão não são os da spec: `ctrl+space` em vez de `Ctrl+Win` ([settings.rs:1388](../../src-tauri/src/settings.rs#L1388)) e `ctrl+alt+m` em vez de `Alt+M`. Não achei aviso de conflito com atalhos do Windows (FR-002-03). Se o hook morrer de vez, o evento `shortcut://hook-dead` é emitido ([handy_keys.rs:121](../../src-tauri/src/shortcut/handy_keys.rs#L121)), mas nenhuma tela o escuta |
| F003 Transcrição             | **Parcial**            | Modelos locais, download retomável com hash, GPU, resgate do português que saía em inglês (`d9fea52`) | Nuvem não iniciada (T-014, T-083): a página de API é uma prévia desativada. A spec recomenda large-v3-turbo; o onboarding do Windows instala o Parakeet v3                                                                                                                                                                                                                                                 |
| F004 Texto                   | **Parcial**            | Limpeza determinística e vocabulário                                                                  | Limpeza por IA, snippets, substituições e estilos não iniciados (T-051 a T-055). A tabela de snippets existe em `db/snippets.rs`, sem uso                                                                                                                                                                                                                                                                  |
| F005 Inserção                | **Pronta**             | Colagem com restauração da área de transferência, métodos alternativos, verificação de janela         | Matriz automática de apps (T-032) não iniciada. Método de inserção, quebra de linha e atraso de digitação não têm tela                                                                                                                                                                                                                                                                                     |
| F006 Modo comando            | **Não iniciada**       | —                                                                                                     | T-056                                                                                                                                                                                                                                                                                                                                                                                                      |
| F007 Notas por voz           | **Não iniciada**       | Só o repositório `db/notes.rs`                                                                        | T-057                                                                                                                                                                                                                                                                                                                                                                                                      |
| F008 Detecção de reunião     | **Parcial**            | Monitor, detector, aviso e regras no backend (Windows e macOS)                                        | Tela de configurações e de regras por app (FR-008-15). Os comandos de [meeting_rules.rs:73](../../src-tauri/src/commands/meeting_rules.rs#L73) não são chamados pela interface. T-119 e T-120 aguardam teste manual                                                                                                                                                                                        |
| F009 Notetaker               | **Parcial**            | Captura em duas trilhas, recuperação, transcrição ao vivo, resumo, busca e Markdown                   | Sem tela: duração máxima (FR-009-08), auto-start, auto-stop, aviso de silêncio, consentimento e modelos de resumo. Sem exclusão automática de áudio. Sem diarização nem remoção de eco (T-082). O AC-009-03 é atendido só em parte (ver ADR-0005)                                                                                                                                                          |
| F010 Hub e configurações     | **Parcial**            | Início, histórico, modelos, configurações, onboarding, bandeja                                        | Não achei como reabrir o onboarding (FR-010-17). "Tentar novamente" não deixa escolher outro modelo (AC-010-03; [history.rs:340](../../src-tauri/src/commands/history.rs#L340)). A bandeja não mostra erro nem modo offline                                                                                                                                                                                |
| F011 Segurança e privacidade | **Parcial, com falha** | Chaves no cofre do sistema, modo offline, atualizações assinadas, hash dos modelos                    | HTTPS obrigatório (FR-011-06, AC-011-06), T-046 e assinatura de código (FR-011-25). Retenção divergente da spec                                                                                                                                                                                                                                                                                            |
| F012 Assistente              | **Pronta**             | Painel, atalho, provedores por API e por CLI                                                          | Testes nativos rasos (`native.rs` 6,8%, `panel.rs` 22,8%), revisão final e teste real de envio, ditado e cancelamento                                                                                                                                                                                                                                                                                      |
| F013 Conectores              | **Parcial**            | Login no Notion e no Azure, leitura, fachada MCP, criação de itens no Azure (`07aea7c`)               | Notion só lê: não há criação de página ([connectors/mod.rs:396](../../src-tauri/src/connectors/mod.rs#L396)). Consulta pelo assistente (T-104) não iniciada. Checkpoints da T-100 não feitos                                                                                                                                                                                                               |

### Detalhe dos problemas mais graves

**Endereço sem criptografia.** `change_post_process_base_url_setting` ([shortcut/mod.rs:1318](../../src-tauri/src/shortcut/mod.rs#L1318)) grava o endereço do provedor `custom` sem conferir o protocolo. A spec manda rejeitar `http://api.exemplo.com` e aceitar `http://localhost`. Só os conectores conferem isso hoje (`connectors/http.rs:36`).

**Escolhas de reunião sem volta.** O aviso grava regras permanentes por app, e nenhuma tela lista ou apaga essas regras. A detecção também não pode ser desligada pela interface: `meeting_detection_enabled` só é lida, em `NotetakerPage.tsx:194`.

**Áudio de reunião guardado para sempre.** A spec pede exclusão 30 dias após o processamento ([data-model.md:272](../../specs/architecture/data-model.md#L272)). A limpeza em `managers/history.rs:386` cobre só ditados. O áudio de reunião sai apenas por exclusão manual.

**Onboarding pede terminal.** O passo do assistente mostra um comando para copiar ([AgentInstallGuide.tsx:45](../../src/components/onboarding/setup/AgentInstallGuide.tsx#L45)). Isso contraria a orientação de que o app resolve tudo sozinho. A T-116 resolve, mas está planejada só para a 1.1.0.

## Situação das tarefas

As tarefas não citadas abaixo estão marcadas como prontas, e não encontrei nada que contradiga a marcação. Isso não equivale a um teste manual de cada uma.

### Onde o `tasks.md` está errado ou desatualizado

| Tarefa ou trecho    | O que diz                        | O que encontrei                                                                                                  |
| ------------------- | -------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Status (linha 18)   | Última versão é 1.0.5-beta.1     | 1.0.5-beta.2 e 1.0.5 já saíram                                                                                   |
| T-061, T-064, T-069 | Prontas                          | **Parciais**: falta toda a tela de configurações e regras                                                        |
| T-041               | "Tela cheia" já existe           | **Não existe**: a opção não tem efeito                                                                           |
| T-021               | Pronta                           | **Parcial**: o duplo toque existe, mas não tem como ser ligado na interface                                      |
| T-042               | Pronta                           | **Parcial**: repetir uma transcrição não permite escolher outro modelo                                           |
| T-067               | Pronta                           | **Parcial**: os modelos de resumo existem no backend, sem tela                                                   |
| T-017               | Não iniciada (v1.1+)             | **Parcial**: há `scripts/model-language-bench.ps1` (`8fb09ae`) e um relatório de precisão; falta a linha de base |
| T-045               | Falta confirmar se a T-118 cobre | **Parcial**: a T-118 não traz a opção de reabrir                                                                 |
| Pendências (lista)  | Não cita                         | Faltam ali: HTTPS, telas de reunião, retenção de áudio, Windows ARM64 e CI                                       |
| Sem tarefa          | —                                | O resgate do português (`d9fea52`) e o aquecimento da GPU (`b0f1845`) saíram na 1.0.5 sem tarefa registrada      |

### Tarefas abertas

| Situação real                            | Tarefas                                                                                                                             |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| **Implementada, falta aceitação manual** | T-044, T-093, T-105, T-106, T-107, T-109, T-119 (faltam Teams e Zoom), T-120                                                        |
| **Parcial**                              | T-017, T-041, T-045, T-046, T-049 (falta assinatura de código), T-081, T-084, T-097, T-098, T-103 (as três últimas: falta o Notion) |
| **Não iniciada**                         | T-014, T-032, T-051 a T-057, T-082, T-083, T-085, T-100, T-104, T-116                                                               |

### Outros documentos desatualizados

- ADR-0002, F010 (FR-010-19) e a spec de produto ainda dizem que a v1 não tem atualização automática.
- O ADR-0004 continua "proposto", embora a etapa 1 e o Azure já tenham sido entregues.
- Os cabeçalhos das specs dizem "Draft". O `LOOP-STATE.md` é de 2026-10-02.

## Testes e critérios de aceite

### O que rodei

| Verificação                                                          | Resultado                                                                                                                                                                                    |
| -------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Testes unitários (`bun run test:unit`), tipos, traduções, formatação | Passaram                                                                                                                                                                                     |
| Lint                                                                 | Passou, com 15 avisos                                                                                                                                                                        |
| Playwright, usando o Edge no lugar do Chromium do projeto            | 203 passaram, **2 falharam**, 84 pulados                                                                                                                                                     |
| Catraca de dívida (`scripts/check-inherited-debt.ts`)                | **Falhou**                                                                                                                                                                                   |
| `cargo test` local                                                   | **Inconclusivo**: não compilou (`can't find crate for std`), antes de qualquer teste do projeto. A máquina estava sem memória virtual e com o disco C: cheio, causa provável, não confirmada |

Não rodei localmente clippy, cobertura nem auditoria de dependências. Eles e os testes Rust passaram no [CI do commit `9d6c826`](https://github.com/pedropenha/transcreveai/actions/runs/48219541063), que tem o mesmo conteúdo do código analisado.

**As duas falhas do Playwright são testes desatualizados, não defeitos do app:**

- `tests/flowbar.spec.ts:91` espera o botão Notas, que vem desligado por padrão desde a T-115.
- `tests/toast.spec.ts:401` espera o ✕ escondido, mas ele fica sempre visível desde a T-120.

O CI não mostrou isso porque o Playwright só roda em pull request ou manualmente, e nunca rodou no GitHub.

### Critérios sem teste

Os critérios abaixo não são citados em nenhum teste ou código. **Isso não prova que não haja teste**: alguns têm cobertura com outro nome.

| Feature | Critérios sem citação                                       |
| ------- | ----------------------------------------------------------- |
| F001    | 04, 05, 06                                                  |
| F002    | 01, 05, 07, 12, 13, 14                                      |
| F003    | 01, 02, 03, 06, 07, 08, 09                                  |
| F004    | 02 a 08 (v1.1+), 09                                         |
| F005    | 02, 03, 04, 06                                              |
| F008    | 02, 06, 08                                                  |
| F010    | 01, 01a, 01b, 02, 03, 05                                    |
| F011    | 02, 04, 05, 06                                              |
| F012    | 01, 03                                                      |
| F013    | Todos os 30, embora existam cerca de 24 testes relacionados |

- **Têm teste relacionado com outro nome:** AC-002-14, AC-003-08, AC-003-09 e AC-011-05.
- **Não têm teste porque falta o comportamento:** AC-001-05, AC-010-03 (escolha do modelo), AC-011-04 e AC-011-06.
- **O teste nativo é mínimo:** `e2e/native/test_smoke.py` tem 3 testes. Ditado, foco, área de transferência e reunião real não são cobertos.

### Validações manuais pendentes

1. Reunião real com Teams e Zoom (T-119) e o aviso com contagem (T-120).
2. Roteiro [notetaker.md](../smoke/notetaker.md): 28 itens, nenhum marcado.
3. Configurações, onboarding e ditado traduzido (T-044, T-045, T-093).
4. Assistente: envio, ditado e cancelamento reais ([assistant-validation.md](../design/assistant-validation.md)).
5. macOS: ditado, áudio do sistema e reunião (T-105, T-106, T-107, T-109).
6. Conectores com contas reais (T-100).

## Próxima versão, CI e segurança

**Para sair a 1.0.6:**

- Subir a versão nos três arquivos (`package.json`, `Cargo.toml`, `tauri.conf.json`). Todos estão em 1.0.5.
- Levar para `main` os 6 commits de CI e dependências que estão só em `integration/v1`.
- Conferir se o instalador ARM64 e a entrada dele no `latest.json` foram publicados. O [Release da 1.0.5](https://github.com/pedropenha/transcreveai/actions/runs/48211620389) terminou com falha. A correção (`rust-toolchain.toml`, `4c2daa1`) passou no [build de teste](https://github.com/pedropenha/transcreveai/actions/runs/48214150221).

**CI:**

- A catraca de dívida falha: 21 arquivos Rust acima de 800 linhas (teto 12) e 132 usos de `unsafe` (teto 63). O maior arquivo é `managers/model.rs`, com 3.402 linhas.
- O build de teste do macOS falha por falta do certificado da Apple (`build-test.yml:40` pede assinatura).
- `integration/v1` não é testada automaticamente: os testes só rodam em `main`, em pull request ou à mão.

**Segurança registrada como dívida:**

- **Correção já disponível:** `rmcp`, preso em 3.5.0, com 3 avisos.
- **Dependem de atualização maior:** `zip`, via atualizador do Tauri (6 avisos), e o SQLite embutido (1 aviso).
- **Outros avisos aceitos:** `zbus`, `chrono`, GTK3, `rand`, `rkyv` e outros, em `src-tauri/deny.toml` e `src-tauri/.cargo/audit.toml`.
- **Política de conteúdo desligada:** `csp` está `null` ([tauri.conf.json:16](../../src-tauri/tauri.conf.json#L16)), registrado no ADR-0003.
- **Sem assinatura de código** no Windows e no macOS.
- **Alertas do Dependabot desativados** no GitHub.

**GitHub:** nenhuma issue e nenhum pull request, abertos ou fechados. A release 1.0.5-beta.1 continua como rascunho. Não achei `TODO` ou `FIXME` relevante no código.

## O que fazer, por prioridade

Esforço relativo: **P** pequeno, **M** médio, **G** grande.

### Bloqueia a v1 (antes da 1.0.6)

| #   | Item                                                                                                                  | Esforço | Depende de                                            |
| --- | --------------------------------------------------------------------------------------------------------------------- | ------- | ----------------------------------------------------- |
| 1   | Exigir HTTPS no provedor personalizado, exceto para servidor local, com teste do AC-011-06                            | P       | —                                                     |
| 2   | Tela de configurações de reunião: ligar ou desligar a detecção, regras por app, auto-start, auto-stop, duração máxima | M       | —                                                     |
| 3   | T-046: "Apagar todos os dados" e "O que é enviado"                                                                    | M       | Decisão 1                                             |
| 4   | Corrigir os dois testes de tela desatualizados                                                                        | P       | —                                                     |
| 5   | Deixar o CI verde: catraca de dívida e build do macOS                                                                 | P       | Decisões 2 e 5 (G se a opção for reduzir a dívida já) |
| 6   | Testar reunião com Teams e Zoom e executar o roteiro manual                                                           | M       | Item 2, para não testar duas vezes                    |
| 7   | Publicar a 1.0.6 e conferir o instalador ARM64                                                                        | P       | Itens 1 a 6, decisão 9                                |

### Importante

| #   | Item                                                                          | Esforço | Depende de         |
| --- | ----------------------------------------------------------------------------- | ------- | ------------------ |
| 8   | Recuperar o atalho sozinho quando o hook morrer de vez e avisar o usuário     | M       | —                  |
| 9   | T-116: instalar Codex e Claude por dentro do app, sem comando de terminal     | G       | Decisão 6          |
| 10  | Exclusão automática do áudio de reuniões                                      | M       | Decisão 3          |
| 11  | Reabrir o onboarding e escolher o modelo ao repetir uma transcrição           | P       | —                  |
| 12  | Fazer "Ocultar em tela cheia" funcionar                                       | M       | —                  |
| 13  | Atualizar `rmcp`                                                              | P       | —                  |
| 14  | Rodar testes e Playwright automaticamente em `integration/v1`                 | P       | Itens 4 e 5        |
| 15  | Assinatura de código no Windows e no macOS                                    | M       | Decisão 2          |
| 16  | Medir de novo bloco inteiro contra cortes na transcrição de reunião           | M       | Decisão 7          |
| 17  | Aceitação manual do macOS, do ditado traduzido e do assistente                | M       | Mac e contas reais |
| 18  | Corrigir `tasks.md`, os documentos desatualizados e os atalhos padrão na spec | P       | Decisão 4          |

### Pode esperar

| #   | Item                                                              | Esforço | Depende de                               |
| --- | ----------------------------------------------------------------- | ------- | ---------------------------------------- |
| 19  | Transcrição na nuvem com chave própria (T-014, T-083)             | G       | Item 1, decisão 8                        |
| 20  | Notion: criar e atualizar páginas (T-097, T-098, T-103)           | G       | Primeiro checkpoint da T-100, decisão 10 |
| 21  | Consulta aos conectores pelo assistente (T-104)                   | M       | Primeiro checkpoint da T-100             |
| 22  | Limpeza por IA, snippets, substituições e estilos (T-051 a T-055) | G       | —                                        |
| 23  | Modo comando e notas por voz (T-056, T-057)                       | G       | —                                        |
| 24  | Diarização e remoção de eco (T-082)                               | G       | —                                        |
| 25  | Telas para duplo toque, método de inserção e modelos de resumo    | M       | —                                        |
| 26  | Atualizar Tauri e SQLite, ativar a política de conteúdo           | G       | —                                        |
| 27  | Dividir os arquivos grandes e reduzir `unsafe`                    | G       | Decisão 5                                |
| 28  | Matriz de apps, acessibilidade e latência (T-032, T-085)          | G       | —                                        |
| 29  | Restante da Flow Bar (T-041)                                      | M       | Adiado para a v2                         |

## Decisões que dependem de você

1. **A T-046 entra na 1.0.6?** Recomendo que sim: é promessa de privacidade da v1.
2. **Pagar pelos certificados de assinatura** da Apple e do Windows? Sem eles, o sistema pode alertar na instalação. Se a resposta for não, basta desligar a assinatura no build de teste do macOS para ele deixar de falhar por isso.
3. **Por quanto tempo guardar o áudio das reuniões?** A spec diz 30 dias. Recomendo avisar antes de apagar gravações que já existem.
4. **Quais atalhos padrão valem?** Recomendo corrigir a spec para `ctrl+space` e `ctrl+alt+m`, que são os que já estão em uso.
5. **Catraca de dívida: subir o teto ou reduzir a dívida?** Recomendo fixar o teto nos números atuais, para impedir piora, e reduzir aos poucos.
6. **Antecipar a T-116?** Recomendo que sim. Até lá, esconder o comando de terminal.
7. **Reuniões: bloco inteiro ou cortes?** O ADR-0005 usa blocos inteiros. O [relatório de precisão](../relatorios/2026-12-08-precisao-da-transcricao.md) mediu 32% de erro com blocos de 60 s e 20% com cortes, em amostra pequena. Recomendo medir de novo antes de mudar.
8. **Qual a prioridade da transcrição na nuvem?** Pode melhorar as reuniões, onde o erro medido foi de 21%, mas o áudio sairia do computador.
9. **Manter o Windows ARM64?** Se sim, a 1.0.6 já deve resolver. Se não, retirar do processo de publicação.
10. **Aceitar o ADR-0004** e confirmar o Notion para a 1.1?

## Limites deste levantamento

- Não abri o app instalado nem fiz ditado ou reunião real. A situação vem de código, testes, commits e CI.
- "Não achei" significa busca no código sem resultado, não prova absoluta de ausência.
- As novidades do Handy não foram conferidas: a cópia local do histórico dele não foi atualizada.
- Os números de precisão são do relatório existente e não foram refeitos.
