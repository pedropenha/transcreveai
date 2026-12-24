# F014 — Espaçamento do texto ditado (correção)

**Status**: Aprovada (2026-12-24) · **Release**: 1.0.x (correção) · **Depende de**: F004 (pipeline), F005 (inserção)

## Contexto

O usuário relatou em 2026-12-24 que a transcrição "às vezes não dá alguns espaços". Os exemplos dele ainda não chegaram, então a causa do caso relatado **não está confirmada**. A investigação separou três origens possíveis:

- **A — Entre dois ditados seguidos** ("Bom dia.Tudo bem?"). **Confirmado no código**: o pipeline apara as pontas do texto e `append_trailing_space` vem desligado (`settings.rs`), então o segundo ditado cola no primeiro. A opção existe, mas fica em Configurações → Avançado, como "Adicionar Espaço Final".
- **B — Dentro de um ditado, entre dois trechos do motor** ("baixarPerfeito"). **Já corrigido** em `filter_spans` (`d9fea52`, 2026-12-08), presente na 1.0.5-beta.2 e na 1.0.5. Vale para o caminho em lote; o texto do streaming (`stream.text().full`) não passa por ele.
- **C — Dentro de um ditado, no texto que o próprio motor devolve** ("certo.Então", "oi,tudo"). **Não reproduzido.** Nenhuma etapa do pipeline repõe espaço depois de pontuação; se o motor omitir, o erro chega ao usuário.

Evidência local (somente leitura, 2026-12-24, app 1.0.5-beta.2 com Parakeet v3): nenhum dos 5 ditados guardados e nenhum dos 82 segmentos de reunião têm palavras grudadas (os únicos acertos do filtro foram "WhatsApp"). Dois pares de ditados foram feitos em menos de 2 min no mesmo app, condição em que A pode acontecer. A amostra é pequena. **Hipótese principal: A.**

## Histórias

- **US-014-01** Quero fazer uma pausa, ditar de novo e o texto continuar com o espaço certo.
- **US-014-02** Não quero espaços sobrando em campo de busca, terminal, senha ou no começo de uma mensagem.
- **US-014-03** Quero que isso funcione sem precisar achar uma configuração.

## Opções avaliadas

| Opção                                                                                     | Prós                                        | Contras                                                                                       | Decisão proposta                                  |
| ----------------------------------------------------------------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| 1. Ligar `append_trailing_space` por padrão                                               | Uma linha de código                         | Deixa espaço sobrando no fim de todo texto (busca, terminal, formulário)                      | Não como padrão; fica como opção                  |
| 2. Lembrar a última inserção e abrir o próximo ditado com espaço quando ele é continuação | Só age quando precisa; vale em qualquer app | Pode errar se o usuário mover o cursor entre os ditados                                       | **Sim, base da correção**                         |
| 3. Ler o caractere antes do cursor (UI Automation no Windows)                             | A resposta mais exata                       | Nem todo app expõe o texto; API nova do Windows no projeto; lê conteúdo da tela (privacidade) | P1, depois de medir quantos erros a opção 2 deixa |

## Requisitos funcionais

### Entre ditados (origem A)

- **FR-014-01** (P0) Nova configuração `insertion_spacing`: `smart` (padrão), `always_trailing` (comportamento atual do "Adicionar Espaço Final") e `none`. Migração: `append_trailing_space = true` → `always_trailing`; `false` → `smart`.
- **FR-014-02** (P0) Em `smart`, o app insere **um espaço antes** do texto quando **todas** as condições valem:
  1. a última inserção foi concluída (`inserted`) na **mesma janela**;
  2. ela aconteceu há no máximo 120 s (`SPACING_CONTINUATION_WINDOW`);
  3. ela não terminou em espaço ou quebra de linha, nem disparou Enter ("enviar" ou envio automático);
  4. o usuário não editou nem navegou desde então (Espaço, Enter, Tab, Esc, Backspace, Delete, setas, Home/End, Page Up/Down, qualquer atalho com Ctrl/Alt/Win ou clique do mouse). Não contam: letras digitadas, os atalhos do próprio app, Alt+Tab (o cursor do texto não sai do lugar) e cliques nas janelas do próprio app, como a Flow Bar;
  5. o novo texto não começa com pontuação de fechamento (`, . ; : ! ? ) ] } …`) nem com quebra de linha.
- **FR-014-03** (P0) A decisão é uma **função pura** (contexto da última inserção + novo texto → prefixo), aplicada no ponto de inserção (`clipboard.rs`), nunca no pipeline. O histórico guarda o texto sem o espaço acrescentado.
- **FR-014-04** (P0) O sinal da condição 4 guarda só um booleano "houve edição ou navegação". Nenhuma tecla é armazenada (NFR-002-03). Se o sinal não estiver disponível na plataforma, a condição conta como **não atendida** e nenhum espaço é inserido.
- **FR-014-05** (P0) "Colar última transcrição", `clipboard_only` e scripts externos não recebem o espaço.
- **FR-014-06** (P1) No Windows, ler o caractere antes do cursor por UI Automation e usá-lo no lugar da heurística quando disponível. Só o último caractere, em memória, nunca em campo de senha. Passa por `ecc:security-reviewer`.

### Dentro de um ditado (origens B e C)

- **FR-014-10** (P0) A etapa 1 do pipeline (FR-004-01) garante espaço depois de `, ; : ! ? …` e `.` quando os dois lados são palavras. Ela **não altera** números ("3.500", "10:30", "1,5"), URLs, e-mails e domínios ("transcreve.ai"), nomes de arquivo ("relatorio.pdf"), siglas ("S.A.") nem termos do dicionário. Para o ponto, só separa quando a palavra seguinte começa com **maiúscula**.
- **FR-014-11** (P0) Emendas do tipo "baixarPerfeito" **não** são separadas por regra de texto: isso quebraria "WhatsApp", "iPhone" e "JavaScript". São evitadas na origem, unindo os trechos do motor com separador.
- **FR-014-12** (P0) O texto final do streaming recebe a mesma garantia de separação do caminho em lote.

## Critérios de aceitação

- **AC-014-01** _Dado_ o Bloco de Notas, _quando_ dito "bom dia" e, 5 s depois, "tudo bem", _então_ o resultado é "Bom dia. Tudo bem."
- **AC-014-02** _Dado_ um ditado inserido, _quando_ aperto Enter e dito outro, _então_ o segundo começa sem espaço.
- **AC-014-03** _Dado_ um ditado inserido na janela A, _quando_ dito na janela B, _então_ o texto em B começa sem espaço.
- **AC-014-04** _Quando_ dito em um campo vazio, sem inserção recente, _então_ não há espaço antes nem depois.
- **AC-014-05** _Dado_ um ditado terminado em "enviar", _quando_ dito a próxima mensagem, _então_ ela começa sem espaço.
- **AC-014-06** "certo.Então vamos" → "certo. Então vamos"; "oi,tudo bem" → "oi, tudo bem". Ficam **iguais** (fora a capitalização já existente): "3.500", "10:30", "1,5", "transcreve.ai", "WhatsApp", "S.A.", "relatorio.pdf", "https://exemplo.com/a?b=c".
- **AC-014-07** _Dado_ `append_trailing_space` ligado antes da atualização, _então_ o comportamento do usuário não muda.
- **AC-014-08** Os exemplos reais enviados pelo usuário viram casos de teste e passam.

## Casos de borda

- Aba do navegador trocada por atalho na mesma janela: a janela é a mesma, e o espaço pode sobrar. Aceito na P0; resolvido pela FR-014-06.
- Fila de ditados (FR-002-16): a decisão usa a inserção que **terminou** por último, na ordem da fila.
- Texto selecionado antes do segundo ditado (será substituído): mouse e setas já desligam o espaço.

## Perguntas em aberto

- `[NEEDS CLARIFICATION]` Exemplos reais do usuário: o espaço falta **entre** dois ditados ou **no meio** de um? **Proposta**: tratar A e C de qualquer forma e fechar o AC-014-08 quando os exemplos chegarem.
- **Resolvido em 2026-12-24 (T-121)**: no Windows, o `handy-keys` só informa clique esquerdo ou direito com Ctrl, Shift, Alt ou Win pressionado. O clique é lido direto do Windows (`GetAsyncKeyState`), no laço que já roda a cada 10 ms. No macOS e no Linux esse sinal e o identificador da janela não existem, então `smart` não acrescenta espaço (FR-014-04); quem precisar usa `always_trailing`.
