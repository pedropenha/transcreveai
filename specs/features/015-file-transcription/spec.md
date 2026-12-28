# F015 — Transcrever arquivo de áudio

**Status**: Aprovada (2026-12-24) ([ADR-0006](../../../docs/adr/0006-audio-do-computador-e-arquivos.md)) · **Release**: v1.1 (proposta) · **Depende de**: F003, F004, F009 (blocos), F010 (Hub)

## Contexto

Pedido do usuário em 2026-12-24: enviar um áudio e receber a transcrição. O caso mais comum esperado é o áudio de WhatsApp (`.ogg`/`.opus`), seguido de gravações do celular (`.m4a`) e vídeos (`.mp4`).

O Wispr Flow **não** faz isso: a [ajuda oficial](https://docs.wisprflow.ai/articles/7689167034-can-i-upload-audio-files-to-wispr-flow-for-transcription) diz que não aceita arquivos em nenhum plano (consultada em 2026-12-24). É uma exceção ao princípio I da constituição, tratada no ADR-0006.

### O que já existe

| Peça                                                 | Onde                           | Falta                                         |
| ---------------------------------------------------- | ------------------------------ | --------------------------------------------- |
| Transcrever um arquivo pela linha de comando         | `--transcribe-file` (`lib.rs`) | Só aceita WAV 16 kHz mono 16-bit              |
| Transcrição em blocos de 60 s, um por chamada        | `meeting/live`, ADR-0005       | Usar com arquivo                              |
| Texto limpo sem obedecer a comandos de voz           | `pipeline::run_transcript`     | —                                             |
| Decodificador `symphonia` 0.5.5 (já no `Cargo.lock`) | FLAC, AAC, Vorbis, OGG, WAV    | MP3, contêiner MP4/M4A e **Opus** (adaptador) |
| Resumo por LLM                                       | `meeting/postprocess`          | Oferecer para arquivo (P1)                    |

## Histórias

- **US-015-01** Quero arrastar um áudio para o app e ler o que foi dito.
- **US-015-02** Quero transcrever um áudio do WhatsApp sem converter nada.
- **US-015-03** Quero copiar o texto ou salvar num arquivo.
- **US-015-04** Quero que um áudio longo mostre progresso e possa ser cancelado.

## Opções avaliadas

| Decisão               | Opções                                                                        | Proposta                                                                                                     |
| --------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Onde fica             | (a) dentro do Notetaker; (b) página própria "Arquivos"; (c) no Início         | **(b)**. Um arquivo não é reunião: não tem participantes nem trilhas. Misturar confundiria a lista e a busca |
| Decodificação         | (a) `symphonia` + adaptador Opus; (b) embutir o FFmpeg; (c) codecs do Windows | **(a)**. Já é dependência. FFmpeg pesa e traz licença extra; os codecs do Windows não valem para Mac e Linux |
| Para onde vai o texto | (a) tela própria com copiar e salvar; (b) colar no cursor                     | **(a)**. Áudio longo colado sem revisão no app em foco é arriscado                                           |

## Requisitos funcionais

- **FR-015-01** (P0) Página **Arquivos** no Hub: botão "Escolher arquivo" e área de arrastar e soltar. Um ou vários arquivos, processados em fila, um por vez.
- **FR-015-02** (P0) Formatos: `ogg`/`opus` (WhatsApp), `mp3`, `m4a`/`aac`, `wav`, `flac` e o áudio de `mp4`. O tipo é identificado pelo **conteúdo**, não pela extensão. Qualquer taxa e número de canais é convertido para 16 kHz mono.
- **FR-015-03** (P0) A decodificação é incremental: o arquivo nunca é carregado inteiro na memória. Limite de 4 h por arquivo.
- **FR-015-04** (P0) Transcrição em blocos de até 60 s, com corte no **silêncio** mais próximo do limite, um bloco por chamada, e concatenação em ordem com separador (FR-014-11). O texto passa por `run_transcript`, sem comandos de voz. O tamanho do bloco sai da medição da T-129: o ADR-0005 adota blocos inteiros de 60 s, mas o [relatório de 2026-12-08](../../../docs/relatorios/2026-12-08-precisao-da-transcricao.md) mediu mais erro com eles (32% contra 20%, amostra pequena).
- **FR-015-05** (P0) Usa o provedor de reuniões configurado (`meeting_provider_id`), com opção de escolher outro modelo e o idioma antes de iniciar.
- **FR-015-06** (P0) O ditado tem **prioridade**: entre dois blocos, um ditado pendente passa na frente. Com reunião gravando, o arquivo espera e a tela explica por quê.
- **FR-015-07** (P0) Progresso (tempo transcrito / total), cancelar, e texto aparecendo bloco a bloco. Se um bloco falhar após a nova tentativa, os demais continuam e o trecho fica marcado com horário e "Tentar novamente".
- **FR-015-08** (P0) Resultado: título (nome do arquivo, editável), duração, texto com horário por bloco, **Copiar** e **Salvar como** `.txt` ou `.md`.
- **FR-015-09** (P0) Persistência: guarda o texto e o nome do arquivo. O áudio original **não é copiado nem alterado**; o caminho completo não vai para o log. Segue a retenção e entra em "Apagar todos os dados" (T-046).
- **FR-015-10** (P0) Erros em linguagem simples: formato não suportado, arquivo sem áudio, corrompido, sem fala, modelo ausente. O app se recupera sozinho quando pode (ex.: oferece baixar o modelo que falta) e nunca pede para o usuário executar comandos.
- **FR-015-11** (P1) "Resumir" com o provedor LLM já configurado e aviso de que o texto será enviado a ele.
- **FR-015-12** (P1) "Abrir com → Transcreve.ai" no Explorador do Windows.
- **FR-015-13** (P1) Traduzir o áudio para português, com o motor aprovado na F016.
- **FR-015-14** (P2) Legenda `.srt`. Exige horário por frase, que os motores locais ainda não preenchem (ADR-0005).

### Fora de escopo

- Baixar áudio de links (YouTube etc.): direitos autorais e termos dos sites.
- Separar quem falou (diarização): T-082.

## Requisitos não funcionais

- **NFR-015-01** 10 min de áudio em ≤ 60 s na RTX 3050 com Parakeet v3, com o modelo já carregado (meta a medir na T-124).
- **NFR-015-02** Memória do decodificador limitada: áudio de 4 h não aumenta o uso além de 200 MB sobre o modelo.
- **NFR-015-03** Com motor local, nenhuma conexão de rede é aberta.
- **NFR-015-04** Arquivo é entrada não confiável: limites de tamanho e duração, sem pânico com arquivo malformado, testes com arquivos corrompidos. Passa por `ecc:security-reviewer`.

## Critérios de aceitação

- **AC-015-01** _Dado_ um áudio de WhatsApp de 30 s em português, _quando_ arrasto para a página Arquivos, _então_ vejo o texto completo e consigo copiar.
- **AC-015-02** O mesmo áudio em `ogg/opus`, `mp3`, `m4a`, `wav` e `flac` produz transcrições equivalentes.
- **AC-015-03** _Dado_ um arquivo de 25 min, _então_ o texto está completo e em ordem, e nenhuma palavra gruda na emenda dos blocos.
- **AC-015-04** _Quando_ dito enquanto um arquivo é processado, _então_ o ditado espera no máximo um bloco e o arquivo continua depois.
- **AC-015-05** _Quando_ cancelo, _então_ o processamento para em até um bloco e posso manter ou descartar o texto já pronto.
- **AC-015-06** _Dado_ um `.mp3` que na verdade é um PDF, _então_ aparece "Este arquivo não tem áudio que eu consiga ler", sem travar o app.
- **AC-015-07** _Dado_ um arquivo só com silêncio, _então_ vejo "Não encontrei fala", e nenhum texto inventado.
- **AC-015-08** _Dado_ um áudio em que alguém diz "enviar" ou "nova linha", _então_ essas palavras aparecem como texto.

## Perguntas em aberto

- `[NEEDS CLARIFICATION]` Guardar uma cópia do áudio para ouvir junto do texto? **Proposta**: não na primeira versão; menos disco e mais privacidade.
- `[NEEDS CLARIFICATION]` O adaptador Opus (`symphonia-adapter-libopus`) é compatível com a versão 0.5.5 em uso e compila nas três plataformas? **Proposta**: primeiro passo da T-123; se falhar, usar `libopus` direto com o demuxer OGG existente.
