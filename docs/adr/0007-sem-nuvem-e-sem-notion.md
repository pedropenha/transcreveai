# ADR-0007: Sem transcrição na nuvem e sem Notion; notas dentro do app

**Date**: 2026-12-24
**Status**: accepted
**Deciders**: Pedro

## Context

O plano previa transcrição por API com chave própria (T-014, T-083) e publicação de resumos no Notion (T-097, T-098, T-103, T-104). Ao ordenar o que falta, o usuário decidiu não seguir com nenhum dos dois e trazer as notas por voz (F007) para já.

## Decision

- A transcrição é **só local**. Os requisitos de nuvem da F003 ficam cancelados.
- A integração com o Notion não avança. As notas ficam no próprio app (F007).
- A IA de texto (resumo de reunião e assistente) continua como está, com Codex, Claude ou chave própria.
- O que já foi publicado (login do Notion em Configurações e Azure DevOps) permanece até decisão específica.

## Alternatives Considered

### Alternativa 1: nuvem só para reuniões

- **Pros**: a latência quase não importa em reuniões, e a precisão tende a subir.
- **Cons**: o áudio sai do computador; exige telas de chave, erro, custo e fallback.
- **Why not**: o usuário prefere investir nos modelos locais (T-129).

### Alternativa 2: Notion como destino das notas

- **Pros**: reaproveita um editor pronto.
- **Cons**: depende de conta, internet e aprovação por envio.
- **Why not**: notas no app são mais simples e ficam no computador.

## Consequences

### Positive

- Nenhum áudio sai do computador, em nenhuma configuração.
- Menos telas, menos superfície de segurança.

### Negative

- Máquinas fracas não têm alternativa de precisão fora dos modelos locais.

### Risks

- **Qualidade local insuficiente mesmo após a T-129** → reabrir esta decisão com os números medidos.
