# F007 — Notas por voz

**Status**: Aprovada para implementação (2026-12-24) · **Release**: 1.0.6 · **Depende de**: F002, F003, F010

## Contexto

Além de ditar no cursor, o usuário quer **tomar notas**: capturar ideias por voz que ficam guardadas no próprio app, sem precisar de um editor aberto. Desde 2026-12-24 as notas do app substituem a integração com o Notion ([ADR-0007](../../../docs/adr/0007-sem-nuvem-e-sem-notion.md)).

A referência visual é o **Notas da Apple** (pedido do usuário): lista à esquerda agrupada por dia, nota aberta à direita com a data no topo, primeira linha como título, tudo salvo sozinho. As notas digitadas durante uma reunião continuam na página da reunião (F009) e não aparecem aqui.

## Histórias

- **US-007-01** Quero apertar um atalho, falar uma ideia e ela ficar salva numa nota, sem mudar de janela.
- **US-007-02** Quero ver, buscar, editar e fixar minhas notas no Hub.
- **US-007-03** Quero saber em que dia cada nota foi feita.
- **US-007-04** Quero copiar uma nota para colar em outro app.

## Requisitos funcionais

### Captura

- **FR-007-01** (P0) Atalho "Nota por voz" (padrão `Ctrl+Alt+N`, editável em Configurações → Atalhos), com o mesmo modo de ativação do ditado (segurar ou alternar). O padrão anterior, `Ctrl+Win+Shift`, não vale: os atalhos padrão reais do app não usam a tecla Win.
- **FR-007-02** (P0) O texto passa pelo pipeline (F004) e é salvo como **nova nota** (`source = voice`). Nada é inserido no app em foco, e a área de transferência não muda.
- **FR-007-03** (P2) Anexar à última nota se criada há menos de N min.
- **FR-007-04** (P0) Após salvar, o app confirma sem tirar o foco da janela em uso.
- **FR-007-05** (P0) O título é a **primeira linha** da nota, como no Notas da Apple. Não há campo de título separado.
- **FR-007-12** (P0) Botão de microfone na página: grava e cria a nota, sem depender do atalho.

### Lista (coluna da esquerda)

- **FR-007-06** (P0) Agrupada pela **data de criação**: Fixadas, Hoje, Ontem, 7 dias anteriores, 30 dias anteriores, depois por mês do ano atual e por ano. Dentro do grupo, a mais nova primeiro. Editar uma nota antiga não a muda de dia.
- **FR-007-13** (P0) Cada item mostra título em negrito, data (hora se for de hoje, dia da semana de 1 a 6 dias atrás, data curta depois) e o começo do texto em cinza.
- **FR-007-14** (P0) Busca por título e texto, sem diferenciar maiúsculas nem acentos, com o termo destacado.

### Nota aberta (coluna da direita)

- **FR-007-15** (P0) No topo, centralizada e discreta, a data completa da criação: "24 de dezembro de 2026 às 10:42". Se a nota foi editada em outro momento, a mesma linha informa "Editada em …".
- **FR-007-07** (P0) Editor de texto simples com salvamento automático (500 ms após parar de digitar, ao trocar de nota, ao sair da página e ao fechar o app). Se a gravação falha, o texto continua na tela, o app tenta de novo sozinho e não troca de nota antes de conseguir. A primeira linha aparece maior, como título. Ditar dentro do editor funciona como em qualquer campo (F005).
- **FR-007-08** (P0) Ações: nova nota, fixar, excluir com **desfazer** por 5 s, copiar.
- **FR-007-16** (P1) Listas com marcadores e de tarefas, com formatação visível no editor.
- **FR-007-09** (P2) "Organizar com IA" (tópicos e tarefas).
- **FR-007-10** (P2) Exportação automática para uma pasta (`.md`).
- **FR-007-11** (P2) Janela de captura rápida. Pastas e etiquetas também ficam para depois.

## Critérios de aceitação

- **AC-007-01** _Dado_ o navegador em foco, _quando_ uso o atalho e digo "comprar café", _então_ nada é digitado no navegador e a nota "Comprar café." está no topo do grupo Hoje.
- **AC-007-02** _Quando_ busco "cafe", _então_ a nota "Comprar café." aparece com o termo destacado, em ≤ 100 ms com 10.000 notas.
- **AC-007-03** _Quando_ copio uma nota e colo em outro app, _então_ o texto chega completo, com as quebras de linha.
- **AC-007-04** _Quando_ saio da página no meio de uma edição, _então_ nada é perdido ao voltar.
- **AC-007-05** _Dada_ uma nota criada ontem, _quando_ a edito hoje, _então_ ela continua em "Ontem", e o topo mostra o dia da criação e o da edição.
- **AC-007-07** _Dado_ que o banco recusa uma gravação, _quando_ clico em outra nota ou saio da página, _então_ o texto digitado não se perde: ele continua na tela (ou volta com a página) e é salvo quando o banco aceita.
- **AC-007-06** _Quando_ excluo uma nota e clico em Desfazer em até 5 s, _então_ ela volta com o texto, a data e a fixação de antes.

## Casos de borda

- Fala sem conteúdo após o pipeline → não salvar; avisar que nada foi ouvido.
- Nota nova deixada em branco → descartada ao sair dela.
- Nota que já existia e teve o texto todo apagado → continua na lista como "Nota sem texto"; só some com Excluir.
- Falha ao salvar a nota de voz → o texto continua no histórico de ditados, com o erro; "Tentar de novo" cria a nota.
