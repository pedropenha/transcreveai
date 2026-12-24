# F016 — Ouvir o computador: legenda em tempo real e tradução

**Status**: Aprovada (2026-12-24) ([ADR-0006](../../../docs/adr/0006-audio-do-computador-e-arquivos.md)) · **Release**: v1.1 (legenda) · v1.2 (tradução, condicionada à T-125) — proposta
**Depende de**: F001, F002, F003, F009 (captura do som do sistema)

## Contexto

Pedido do usuário em 2026-12-24: um atalho que funcione como o ditado, mas ouvindo **o computador** em vez do microfone, com o texto aparecendo na tela em tempo real. Dois usos:

1. **Sem som**: está sem fone ou não quer ouvir, e prefere ler.
2. **Outro idioma**: vê um vídeo em inglês e quer a legenda em **português**.

### O que já existe

- **Captura do som do sistema** (Windows WASAPI, macOS ScreenCaptureKit): pronta, usada pelo Notetaker (`audio_toolkit/audio/loopback.rs`).
- **Transcrição contínua** com texto provisório e confirmado: pronta para o microfone (`streaming.rs`); exige modelo com streaming.
- **Modelo com streaming em português e inglês**: Nemotron Streaming 3.5, no catálogo (0,6B; 0,5 GB em Q4). O ADR-0005 registrou que ele erra nomes que o Parakeet acerta.
- **Tradução**: o app só traduz **para o inglês** (T-093). O motor aceita outros destinos, mas `cpp_translation_task` fixa `"en"`.
- **Inglês → português**: o **Canary 1B v2** traduz entre inglês e 24 idiomas, inclusive português ([ficha](https://huggingface.co/nvidia/canary-1b-v2), CC-BY-4.0). Está no catálogo (0,7 GB em Q4; 1,1 GB em Q8).

Alternativa do sistema: as Legendas ao Vivo do Windows 11 só traduzem para **inglês e chinês simplificado**, e só em Copilot+ PC ([Microsoft](https://support.microsoft.com/windows/b52da59c-14b8-4031-aeeb-f6a47e6055df), consultada em 2026-12-24). Não atendem ao caso inglês → português.

## Opções avaliadas

### Onde o texto aparece

| Opção                                   | Faz sentido? | Por quê                                                                                           |
| --------------------------------------- | ------------ | ------------------------------------------------------------------------------------------------- |
| Faixa de legenda flutuante sobre a tela | **Sim**      | É o uso pedido; não interfere no vídeo nem no foco                                                |
| Digitar no campo onde está o cursor     | **Não**      | Vendo um vídeo não há campo de texto; o texto iria para um lugar imprevisível (comentário, busca) |
| Guardar tudo para copiar ao final       | **Sim**      | Aproveita o que já foi transcrito; opcional e desligado por padrão                                |

### Como traduzir para o português

| Opção                                                       | Prós                                                              | Contras                                                                                                                   | Proposta                             |
| ----------------------------------------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| 1. **Canary 1B v2**: áudio em inglês → texto em português   | Local, privado, grátis; um modelo só; motor e catálogo já prontos | Sem streaming: a legenda sai por frase, com atraso; exige informar o idioma de origem; treinado com português de Portugal | **Candidata principal**, medir antes |
| 2. Legenda com streaming + tradução pelo LLM já configurado | Qualidade provavelmente maior; português do Brasil                | O texto do vídeo sai da máquina; custo contínuo; depende de internet                                                      | Segunda opção, opcional              |
| 3. Legenda com streaming + modelo local só de tradução      | Local; separa ouvir de traduzir                                   | Motor novo no app; dois modelos na memória de vídeo                                                                       | Só se a 1 falhar na medição          |
| 4. Whisper                                                  | Já existe no app                                                  | Só documenta tradução **para** o inglês                                                                                   | **Descartada**                       |

## Histórias

- **US-016-01** Quero apertar um atalho e ler o que o vídeo está dizendo.
- **US-016-02** Quero ler em português um vídeo falado em inglês.
- **US-016-03** Quero que funcione com o computador no mudo.
- **US-016-04** Quero mover a legenda e mudar o tamanho da letra.
- **US-016-05** Quero ver claramente quando o app está ouvindo o computador, e parar na hora.

## Requisitos funcionais

### Sessão (v1.1)

- **FR-016-01** (P0) Ação `caption_toggle`: um toque liga, outro desliga. Atalho proposto `Ctrl+Alt+L`, configurável com as regras de conflito da F002. Também na bandeja; botão na Flow Bar opcional, desligado por padrão.
- **FR-016-02** (P0) Captura **só** o som do sistema, pelo dispositivo de saída padrão; o microfone não é aberto. A troca de dispositivo segue a FR-009-04.
- **FR-016-03** (P0) Os sons do próprio Transcreve.ai (avisos) não viram legenda.
- **FR-016-04** (P0) Para sozinha após 10 min sem fala (configurável), com aviso, e ao bloquear a tela.
- **FR-016-05** (P0) Convivência: ditar durante a legenda pausa a transcrição da legenda e a retoma depois, sem misturar os textos. Com Notetaker ativo, a legenda não inicia e o app explica o motivo.

### Legenda na tela (v1.1)

- **FR-016-10** (P0) Janela própria, sem foco, sempre no topo, com clique atravessando fora dos controles. Mostra 2 linhas (1 a 4), fundo com contraste AA e texto de 18 a 48 px.
- **FR-016-11** (P0) Texto confirmado não muda mais; o provisório aparece em tom mais claro. Rola por linha, sem piscar. Some após 5 s de silêncio e volta com a fala.
- **FR-016-12** (P0) Arrastar para mover; posição salva por monitor. Ao passar o mouse: parar, idioma, tamanho da letra e copiar.
- **FR-016-13** (P0) Indicador "Ouvindo o computador" sempre visível durante a sessão (constituição III.4), mesmo sem fala, e na bandeja.
- **FR-016-14** (P0) Sem som chegando após 10 s: "Nenhum som no computador. O vídeo pode estar no mudo no próprio player."
- **FR-016-15** (P1) "Guardar o texto desta sessão" (desligado por padrão): ao parar, abre o texto na página Arquivos (F015).

### Motor (v1.1)

- **FR-016-20** (P0) Usa um modelo com streaming do catálogo. Se não houver um instalado, o app oferece o download dentro do próprio fluxo, com tamanho e progresso.
- **FR-016-21** (P0) Se a máquina não acompanhar (atraso acima de 8 s), o app descarta o áudio atrasado, marca "…" e segue no tempo atual. A legenda nunca acumula atraso.

### Tradução (v1.2, condicionada ao portão)

- **FR-016-30** (P0) Seletor "Legenda em": _Idioma original_ (padrão) ou _Português_. O idioma de origem é escolhido pelo usuário; padrão inglês.
- **FR-016-31** (P0) O plano de execução do motor aceita qualquer idioma de destino que o modelo anuncie. O atalho da T-093 (para inglês) mantém o comportamento.
- **FR-016-32** (P0) A tradução local corta por pausa da fala, com trechos de no máximo 12 s, e mostra a legenda por frase inteira.
- **FR-016-33** (P1) Mostrar original e tradução juntos, em duas linhas.
- **FR-016-34** (P1) Tradução pelo LLM configurado: opt-in separado, com aviso de que o texto sai da máquina e do custo contínuo; bloqueada no modo offline.

## Portão da tradução (T-125)

Antes de construir a tradução, medir com 10 trechos reais de 1 min (inglês, com sotaques e fundo musical variados), na RTX 3050 de 6 GB:

| Medida                                                | Aprovado se                               |
| ----------------------------------------------------- | ----------------------------------------- |
| Atraso entre o fim da frase e a legenda               | p50 ≤ 2 s e p95 ≤ 4 s                     |
| Frases compreensíveis e fiéis, avaliadas pelo usuário | ≥ 85 %                                    |
| Frases perdidas ou inventadas                         | ≤ 5 %                                     |
| Memória de vídeo com o navegador tocando vídeo        | Cabe em 6 GB sem erro nem travar o vídeo  |
| Captura com o Windows no mudo                         | Funciona, ou a limitação fica documentada |

Risco conhecido: o ADR-0005 mostrou que cortar o áudio por fala piora o texto (15% das falas sem texto no Nemotron). Por isso o portão vem **antes** da interface de tradução. Se a opção 1 reprovar, medir a 2; se a 2 também reprovar, a F016 fica só com a legenda no idioma original.

## Requisitos não funcionais

- **NFR-016-01** Legenda original: texto provisório em ≤ 1,5 s (p50) após a fala (meta a medir na T-125).
- **NFR-016-02** Áudio só em memória, nunca em disco. Com motor local, nada sai da máquina.
- **NFR-016-03** A legenda não derruba quadros do vídeo de forma perceptível (1080p60 no navegador).
- **NFR-016-04** Uma sessão de 2 h não aumenta a memória de forma contínua.

## Critérios de aceitação

- **AC-016-01** _Dado_ um vídeo em português no navegador, _quando_ aperto o atalho, _então_ a legenda acompanha a fala, e o vídeo continua em foco.
- **AC-016-02** _Dado_ o volume do **Windows** no mudo, _quando_ ligo a legenda, _então_ ela funciona. Com o **player** no mudo, aparece o aviso da FR-016-14.
- **AC-016-03** _Dado_ um vídeo em tela cheia no navegador, _então_ a legenda aparece sobre ele.
- **AC-016-04** _Quando_ dito uma mensagem durante a legenda, _então_ o ditado sai só com a minha fala e a legenda só com a do vídeo.
- **AC-016-05** _Quando_ aperto o atalho de novo, _então_ a captura para em ≤ 500 ms e o indicador some.
- **AC-016-06** _Dado_ 3 min só de música instrumental, _então_ nenhuma frase inventada aparece.
- **AC-016-07** (v1.2) _Dado_ um vídeo em inglês e "Legenda em: Português", _então_ a legenda sai em português dentro dos limites do portão.
- **AC-016-08** (v1.2) _Dado_ o modo offline, _então_ a tradução local funciona e a por LLM fica indisponível, com explicação.

## Casos de borda

- Jogo em tela cheia **exclusiva**: a legenda pode não aparecer; limitação documentada.
- Conteúdo protegido (DRM): pode chegar mudo; cai no aviso da FR-016-14. O app não tenta contornar a proteção.
- Várias fontes ao mesmo tempo (vídeo e música): tudo se mistura. Escolher um único aplicativo fica como P2.
- Voz de outra pessoa numa chamada: a legenda ouve os participantes; vale o lembrete de consentimento da F009 se o texto for guardado.

## Perguntas em aberto

- `[NEEDS CLARIFICATION]` Idiomas de origem na tradução: só inglês ou também espanhol? O Canary traduz de e para o inglês, então não cobre espanhol → português. **Proposta**: só inglês.
- `[NEEDS CLARIFICATION]` Nemotron ou outro modelo com streaming na legenda original? **Proposta**: decidir na T-125, junto da medição.
