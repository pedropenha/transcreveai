# ADR-0006: Transcrever arquivos e o áudio do computador, além do que o Wispr Flow faz

**Date**: 2026-12-24
**Status**: accepted
**Deciders**: Pedro

## Context

O usuário pediu duas funções: transcrever um arquivo de áudio (F015) e legendar em tempo real o que toca no computador, com tradução para português (F016). O princípio I da constituição proíbe funções que o Wispr Flow não tem. O Wispr não aceita arquivos ([ajuda oficial](https://docs.wisprflow.ai/articles/7689167034-can-i-upload-audio-files-to-wispr-flow-for-transcription)), e uma busca rápida não encontrou legenda ao vivo nele. O princípio VIII só permite traduzir quando o usuário pede, o que aqui acontece.

A maior parte da base existe: captura do som do sistema, transcrição em blocos, streaming e um modelo local que traduz inglês → português (Canary 1B v2).

## Decision

Abrir uma exceção explícita ao princípio I para F015 e F016, restrita ao que as duas specs descrevem. Entregar em ordem: correção dos espaços (F014), arquivos (F015), legenda no idioma original (F016 v1.1) e, só depois de aprovada a medição da T-125, a tradução (F016 v1.2).

A constituição registra a exceção no princípio I, e o `product-spec.md` atualiza "Fora de escopo".

## Alternatives Considered

### Alternativa 1: manter a paridade estrita

- **Pros**: escopo menor; foco na qualidade do ditado.
- **Cons**: ignora uma demanda real; desperdiça uma base quase pronta.
- **Why not**: o custo é baixo perto do valor, principalmente em arquivos.

### Alternativa 2: indicar as Legendas ao Vivo do Windows

- **Pros**: custo zero.
- **Cons**: só traduz para inglês e chinês simplificado, e exige Copilot+ PC ([Microsoft](https://support.microsoft.com/windows/b52da59c-14b8-4031-aeeb-f6a47e6055df)).
- **Why not**: não atende ao caso inglês → português.

### Alternativa 3: estender o Notetaker

- **Pros**: já captura o som do sistema e guarda o texto.
- **Cons**: entrega texto a cada ~60 s (ADR-0005) e grava o áudio em disco.
- **Why not**: legenda precisa de segundos, não de um minuto, e não deve gravar nada por padrão.

## Consequences

### Positive

- Atende aos dois usos pedidos com processamento local.
- Reaproveita captura, blocos, streaming e catálogo de modelos.

### Negative

- O produto passa a ter funções próprias, sem referência do Wispr para decidir comportamento.
- Mais uma janela sempre no topo e mais um modo disputando o motor local.

### Risks

- **Tradução local lenta ou ruim em trechos curtos** → a T-125 mede antes de construir a interface.
- **Memória de vídeo insuficiente em 6 GB** (ditado + resgate de idioma + legenda) → medir na T-125; descarregar o modelo ocioso.
- **Decodificar arquivos não confiáveis** → limites, testes com arquivos corrompidos e revisão de segurança (NFR-015-04).
