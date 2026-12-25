# F011 — Segurança e privacidade

**Status**: Draft · **Release**: v1 · **Transversal** (vale para todas as features)

## Contexto

O app escuta o microfone, instala um hook global de teclado, injeta teclas, lê o clipboard e guarda chaves de API pagas. Isso exige cuidado explícito — tanto para proteger o usuário quanto para não ser tratado como malware.

## Requisitos funcionais

### Segredos

- **FR-011-01** Chaves de API são gravadas **somente** no cofre do SO — o "secret manager" de `rules/common/security.md` (Windows Credential Manager, entrada `Transcreve.ai/provider/<provider_id>`; macOS Keychain). Variáveis de ambiente só em testes/CI.
- **FR-011-02** O frontend só **escreve** chaves (`secret_set`); não existe comando para lê-las. A UI mostra `••••` + últimos 4 caracteres (`secret_hint`).
- **FR-011-03** Chaves nunca aparecem em: logs (redação automática de padrões `sk-…`, `gsk_…`, `Bearer …`, `x-api-key`), mensagens de erro, relatórios de crash, exportação de configurações, SQLite.
- **FR-011-04** Excluir um provedor apaga a entrada do cofre.
- **FR-011-05** Validação de formato por provedor antes de salvar (aviso, não bloqueio) + "Testar conexão".

### Rede

- **FR-011-06** Somente HTTPS, exceto `http://` para `localhost`, `127.0.0.1`, `::1` (Ollama, servidores locais). Um redirecionamento não sai deste computador nem entra nele: o que vai para um servidor local fica local.
- **FR-011-07** O app só se conecta a: URLs de download do catálogo de modelos, o provedor LLM configurado pelo usuário (BYOK), os serviços que ele conectou (F013) e o servidor de atualização. Nenhuma outra conexão de saída (verificável).
- **FR-011-08** **Modo offline** (Configurações e bandeja): bloqueia toda chamada de rede a provedores e a serviços conectados, e a busca por versões novas; a UI indica claramente. O que não sai do computador continua: ditado, detecção, gravação e transcrição de reuniões, e um provedor em `localhost` ou o Apple Intelligence. Só um download de modelo pedido pelo usuário ainda usa a rede.
- **FR-011-09** Sem telemetria/analytics na v1. Relatório de erro só é gerado localmente e o usuário decide enviar (P2).
- **FR-011-10** Respeitar proxy do sistema / `HTTPS_PROXY`.

### O que sai da máquina (transparência)

- **FR-011-11** Tela "O que é enviado" em Privacidade, gerada a partir da configuração atual. Cada linha diz o destino pelo nome, ou que nada é enviado; o que ainda está sendo lido, ou não pôde ser verificado, nunca aparece como seguro:
  | Dado | Para quem | Quando |
  |---|---|---|
  | Áudio dos ditados e das reuniões | Ninguém: a transcrição é local | — |
  | Texto do ditado | Provedor LLM escolhido | Só no atalho de ditado com IA, se ligado |
  | Transcrição, notas e título da reunião | Provedor LLM escolhido e, se o login dele expirar, os outros provedores configurados que assumem o resumo | Resumo (F009) |
  | Perguntas ao assistente, com trechos de ditados e reuniões recentes | Provedor do assistente | A cada pergunta (F012) |
  | Itens para serviços conectados | Os serviços conectados | Só o que o usuário mandar (F013) |
  | Modelos de voz e versões novas | Ninguém: o app só baixa | — |

  Um provedor neste computador (`localhost`, Apple Intelligence) aparece como "Fica neste computador". O título da janela só vai ao LLM com `send_window_title` ligado, a partir da v1.1.

### Dados locais

- **FR-011-12** Retenção configurável (ver [data-model](../../architecture/data-model.md#4-retenção)); limpeza automática.
- **FR-011-13** "Apagar todos os dados": remove banco, áudios (inclusive o áudio preservado de sessões falhas em `audio/dictations`, F002/T-022), notas, reuniões, modelos (opcional) e segredos, com confirmação digitada. As chaves, as conexões e os dados da web view saem na hora; os arquivos, na próxima abertura, antes de qualquer coisa os ler — por isso o app reinicia sozinho. Uma falha não poupa o resto, e a próxima abertura diz se algo ficou (arquivo em uso, ou cofre do sistema que não respondeu). Não pode ser pedido durante um ditado ou uma reunião. Da pasta de modelos compartilhada com outros programas, só saem os arquivos dos modelos que o app oferece.
- **FR-011-14** P2: criptografia do banco (SQLCipher) com chave no cofre do SO.
- **FR-011-15** Arquivos criados com permissões apenas do usuário (pasta em `%APPDATA%`, herdando ACL do perfil).

### Gravação e consentimento

- **FR-011-16** Nunca gravar sem sessão explícita (ou auto-início habilitado pelo usuário). Se o "microfone aquecido" (P2, FR-002-10) vier a existir, o pré-roll fica só em memória e é descartado continuamente.
- **FR-011-17** Indicador de gravação sempre visível (Flow Bar + bandeja) — não configurável.
- **FR-011-18** Aviso de consentimento para reuniões (F009 FR-009-02).

### Hook de teclado e injeção

- **FR-011-19** O hook só compara eventos com as combinações configuradas; **não** registra, armazena ou transmite teclas. Mudanças em `hotkeys/`, `secrets/`, `insertion/` e nos provedores de rede disparam os gatilhos de segurança de `rules/common/code-review.md` (`ecc:security-reviewer`).
- **FR-011-20** Eventos injetados são marcados e ignorados pelo próprio hook.
- **FR-011-21** O app roda **sem** privilégios de administrador; não oferece "executar como admin".

### LLM e injeção de prompt

- **FR-011-22** Chamadas de LLM **sem ferramentas**; a saída é sempre tratada como texto a inserir, nunca como comando.

  Exceção autorizada F013: assistente/Notetaker pode devolver proposta estruturada tipada, validada no backend e revisada pelo usuário antes de publicação no conector. Credenciais OAuth nunca entram no modelo. Isso não habilita ferramentas gerais no pipeline de texto ou resumo.

- **FR-011-23** Conteúdo do usuário (ditado, seleção, transcrição) sempre delimitado e declarado como dado no prompt; salvaguardas de saída da F004 (FR-004-15).

### Cadeia de suprimentos

- **FR-011-24** Modelos baixados verificados por SHA-256 fixado no catálogo; download só de URLs do catálogo ou de arquivo importado pelo usuário.
- **FR-011-25** Instalador e binários assinados; atualizações assinadas (chave do updater do Tauri).
- **FR-011-26** Auditoria de dependências conforme `rules/rust/security.md` (`cargo audit`, `cargo deny check`) e equivalente para o frontend; lockfiles versionados.
- **FR-011-27** Nenhum servidor HTTP/WebSocket local exposto na v1 — por isso os itens de `rules/common/security.md` sobre endpoints (CSRF, rate limiting, autenticação) não se aplicam hoje. Se um dia existir um (ex.: MCP, como o Wispr tem), esses itens passam a valer integralmente.

  F013 autoriza callback OAuth temporário de loopback, com state/PKCE, limite de tamanho, tentativa de uso único e timeout, e IPC de bridge local pareado. Não autoriza listener MCP TCP público. Saída de rede inclui endpoints OAuth e APIs/MCP dos conectores habilitados, conforme FR-013-06/22/23 e [oauth.md](../013-connectors/oauth.md); offline bloqueia essas chamadas. Privacidade deve discriminar conteúdo enviado ao serviço e contexto enviado à IA.

## Critérios de aceitação

- **AC-011-01** _Dado_ uma chave salva, _quando_ procuro o valor da chave em todo `%APPDATA%\br.com.creator4all.transcreve.ai` e `%LOCALAPPDATA%\br.com.creator4all.transcreve.ai` (banco, logs, settings), _então_ não encontro nenhuma ocorrência.
- **AC-011-02** _Dado_ o modo offline e provedor em nuvem selecionado, _quando_ dito, _então_ nenhuma conexão sai da máquina (monitor de rede) e o ditado usa o local ou mostra erro claro.
- **AC-011-03** _Dado_ o modo debug desligado, _então_ os logs não contêm texto transcrito, apenas metadados (tamanhos, latências, códigos de erro).
- **AC-011-04** _Quando_ uso "Apagar todos os dados", _então_ banco, áudios, notas e entradas do cofre são removidos.
- **AC-011-05** _Quando_ altero o SHA-256 de um modelo no catálogo de teste, _então_ o download é rejeitado.
- **AC-011-06** _Dado_ `base_url = http://api.exemplo.com`, _então_ a configuração é rejeitada; `http://localhost:11434/v1` é aceito.

## Notas legais (não é aconselhamento jurídico)

- Gravação de conversas: informar os participantes é boa prática e pode ser exigência legal/contratual; a LGPD trata voz e transcrições como dados pessoais. O app facilita o aviso, mas a responsabilidade é do usuário.
- Termos dos provedores de API (retenção de dados, uso para treino) variam; a tela de provedores deve linkar a política de cada um.
