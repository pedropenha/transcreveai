# F008 — Detecção de reunião e popup

**Status**: Draft · **Release**: v1 · **Depende de**: F001 (slot de toast), F009

## Contexto

Ao entrar numa chamada (Zoom, Teams, Meet, Slack, Discord…), o app mostra um toast discreto oferecendo iniciar o Notetaker (prints 3 e 4 em [research](../../product/research-wispr-flow.md#o-que-os-prints-mostram)). Tudo é detectado **localmente**, sem ler áudio antes da confirmação.

## Histórias

- **US-008-01** Quero ser lembrado de gravar notas quando entro numa reunião.
- **US-008-02** Quero iniciar com um clique, sem abrir o app.
- **US-008-03** Quero que certas reuniões/apps iniciem sozinhos e outros nunca perguntem.
- **US-008-04** Quero que a gravação pare sozinha quando a chamada terminar.

## Sinais de detecção (Windows)

| Sinal                                   | Fonte                                                                                                                                                                                                                                                                      | Uso                                             |
| --------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| **S1 — Mic em uso por outro processo**  | Sessões WASAPI de captura: `IAudioSessionManager2` de cada endpoint de captura ativo; sessão `Active` (fora a de sons do sistema) ⇒ o processo está capturando agora. Pid → exe; `msedgewebview2.exe` é atribuído ao ancestral que o hospeda (Teams novo). Polling de 2 s. | Sinal principal; identifica o executável.       |
| **S2 — Janela/processo conhecido**      | Lista de regras (`meeting_app_rules`): exe + regex de título                                                                                                                                                                                                               | Identifica o app e rotula (ex.: "Google Meet"). |
| **S3 — Sessão de áudio de saída ativa** | WASAPI `IAudioSessionManager2` (sessões `Active` por PID)                                                                                                                                                                                                                  | Aumenta a confiança (P1).                       |

> **Por que não o ConsentStore (T-119, 2026-12-03):** a v1 lia `HKCU\…\CapabilityAccessManager\ConsentStore\microphone` (`LastUsedTimeStop == 0` ⇒ em uso). No Windows 11 26H2 (build 26300) esses valores deixaram de ser atualizados no registro, e a detecção parou. As sessões de áudio são a API documentada para o mesmo fato e não dependem da versão do Windows.

### Regras embutidas (editáveis)

Na **v1** o conjunto embutido é **Zoom, Teams, Meet (navegador) e Webex** (ADR-0002); as demais linhas entram na v1.1+. Regras adicionadas pelo usuário funcionam já na v1.

| Rótulo          | Exe                                                               | Título (regex, aproximado — validar na implementação) | Release |
| --------------- | ----------------------------------------------------------------- | ----------------------------------------------------- | ------- |
| Zoom            | `Zoom.exe`                                                        | `Zoom Meeting\|Reunião Zoom\|Zoom Workplace`          | v1      |
| Microsoft Teams | `ms-teams.exe`, `Teams.exe`                                       | reunião/chamada ativa (janela de chamada)             | v1      |
| Google Meet     | `chrome.exe`, `msedge.exe`, `firefox.exe`, `brave.exe`, `arc.exe` | `^Meet -\|meet\.google\.com`                          | v1      |
| Webex           | `CiscoCollabHost.exe`, `webexmta.exe`                             | —                                                     | v1      |
| Slack Huddle    | `slack.exe`                                                       | `Huddle`                                              | v1.1+   |
| Discord         | `Discord.exe`                                                     | (mic em uso basta)                                    | v1.1+   |
| Whereby / Jitsi | navegadores                                                       | `Whereby\|Jitsi Meet`                                 | v1.1+   |

## Requisitos funcionais

### Detecção

- **FR-008-01** Monitorar S1 com `RegNotifyChangeKeyValue` na árvore da chave (fallback: polling a cada 2 s). Ignorar o próprio executável.
- **FR-008-02** **Reunião detectada** quando: S1 aponta um processo **e** (esse processo casa uma regra `ask`/`auto_start` **ou** — para navegadores — alguma janela do processo casa o título da regra, atualmente ou nos últimos 10 min), estável por ≥ 5 s (debounce).
- **FR-008-03** "Detectar qualquer chamada" (padrão desligado): S1 sozinho por ≥ 10 s em processo que não seja navegador nem esteja na lista de ignorados (gravadores de voz, apps de ditado, o próprio app) também dispara, rotulado com o nome do produto do executável.
- **FR-008-04** **Fim da reunião** quando: o processo libera o mic por ≥ 15 s, **ou** o processo termina, **ou** (navegador) nenhuma janela casa mais o título e o mic foi liberado.
- **FR-008-05** Cada detecção tem `detection_id`; a mesma reunião não gera dois toasts (chave: exe + PID + início).
- **FR-008-06** Enquanto o **próprio** app estiver gravando (ditado/reunião), mudanças de S1 causadas por ele são ignoradas.

### Toast (UX)

- **FR-008-07** Toast sempre expandido (sem depender de hover), ancorado acima da Flow Bar (ou canto inferior direito, configurável), card escuro arredondado: à esquerda o **ícone do app** (PNG fornecido pelo detector em `icon`, logo embutido por `app_label` ou glifo de vídeo genérico), no centro **"Reunião detectada"** em negrito e abaixo "● Agora · <App>" (ponto verde; o rótulo do app também é tooltip). Não-ativável (não rouba foco).
- **FR-008-08** À direita, botão **creme "Iniciar Notetaker"** (com ícone de barras de áudio) seguido de um segmento com **▾** que abre o menu abaixo. O **✕** (dispensar) é discreto: canto superior do card, visível ao passar o mouse ou com foco de teclado. Menu ▾:
  - Iniciar só com microfone
  - Sempre iniciar automaticamente para <App>
  - Nunca perguntar para <App>
  - Ignorar esta reunião
- **FR-008-16** A detecção entrega ao iniciar (`detector://start-requested`) o rótulo, o nome do exe **e o caminho do exe** (`exe_path`, opcional). A sessão valida o caminho (`is_safe_exe_path`: local `X:\…\*.exe`, ≤ 520 caracteres) e o persiste em `meetings.app_exe_path` junto com `app_exe`/`app_label`, para a lista do Notetaker exibir o ícone do app (F009 FR-009-28).
- **FR-008-09** "Iniciar Notetaker" → chama `meeting_start` (F009) com app/rótulo; o toast vira confirmação "Gravando · <App>" por 3 s e some; a Flow Bar passa a `meeting_recording`.
- **FR-008-10** O toast recolhe após 30 s para um indicador pequeno na Flow Bar (ponto âmbar) que reabre o toast ao hover, até a reunião terminar. O ✕ fica sempre visível e mostra o tempo restante como um anel que se esvazia; passar o mouse sobre o toast, o foco do teclado nele ou o ▾ aberto pausam a contagem, e reabrir pelo ponto âmbar a recomeça. Recolhido sem resposta, o toast reaparece na tela do Notetaker como "Reunião detectada", com o logo do app, "Iniciar Notetaker" e dispensar; o cartão some quando a reunião termina, a gravação começa ou o usuário responde. Fechar no ✕ dispensa a detecção (AC-008-07) e não leva nada ao Notetaker.
- **FR-008-11** Som de notificação opcional (padrão desligado).
- **FR-008-12** Não mostrar toasts com "Não perturbe"/foco do Windows ativo ou em tela cheia, exceto se o usuário optar; a detecção continua (indicador na Flow Bar).

### Automação

- **FR-008-13** "Iniciar automaticamente" (global ou por regra `auto_start`): inicia a gravação sem perguntar e mostra toast "Gravando · <App>" com botão "Parar".
- **FR-008-14** Auto-stop (padrão ligado): no fim da reunião (FR-008-04), se a gravação foi iniciada por detecção ou pertence àquele app, mostrar toast "A reunião terminou — finalizando em 15 s" com **"Continuar gravando"**; sem ação, encerra (F009).
- **FR-008-15** Configurações: Detectar reuniões (on/off) · Detectar qualquer chamada · Iniciar automaticamente · Auto-stop · Posição do toast · Lista de regras por app (ask / auto / ignore) com adicionar/editar/remover. A lista mostra **uma linha por app**: as regras de fábrica com o mesmo nome (o detector tem uma por programa) mudam juntas e não podem ser removidas, só silenciadas. Para um navegador, a regra exige um trecho do título da janela, digitado como texto comum. Um programa com o mesmo título tem uma regra só: a tela aponta a que já existe em vez de criar outra. Com "Gravar sem perguntar" ligado, a lista avisa que os apps em "Perguntar" também gravam sozinhos. O modo offline não pausa a detecção (FR-011-08).

## Requisitos não funcionais

- **NFR-008-01** Detecção ≤ 7 s após o app de reunião abrir o mic (p95).
- **NFR-008-02** Custo em repouso ≤ 0,5 % CPU (baseado em notificação, não polling agressivo).
- **NFR-008-03** Nenhum áudio é lido para detectar reuniões.

## Critérios de aceitação

- **AC-008-01** _Dado_ a detecção ligada, _quando_ entro numa reunião do Google Meet no Chrome, _então_ em ≤ 7 s aparece o toast "Reunião detectada · Google Meet" e o foco continua no Chrome.
- **AC-008-02** _Quando_ o toast aparece, _então_ já mostra o ícone do app, "Reunião detectada", "Iniciar Notetaker" e ▾ (sem hover), e o ✕ com o anel de contagem; _quando_ clico em "Iniciar Notetaker", _então_ a gravação começa e a Flow Bar mostra o cronômetro.
- **AC-008-03** _Dado_ "Nunca perguntar para Discord", _quando_ entro numa chamada no Discord, _então_ nenhum toast aparece.
- **AC-008-04** _Dado_ auto-start para Zoom, _quando_ entro numa reunião Zoom, _então_ a gravação começa sem clique e o toast de gravação aparece.
- **AC-008-05** _Dado_ uma gravação iniciada por detecção, _quando_ saio da chamada, _então_ após 15 s a gravação para e o processamento começa; _se_ clico em "Continuar gravando" antes, _então_ ela continua.
- **AC-008-06** _Quando_ uso o próprio ditado do app, _então_ nenhum toast de reunião aparece.
- **AC-008-07** _Dado_ que dispensei o toast (✕), _então_ ele não reaparece para a mesma reunião; numa nova reunião, reaparece.
- **AC-008-08** Matriz manual: Zoom, Teams (novo), Meet (Chrome/Edge), Webex — registrar detecção e fim. Na v1 é roteiro manual parcial (T-069); Slack/Discord/WhatsApp entram na v1.1+.

## Casos de borda

- Meet em aba não ativa: título da janela não mostra "Meet" → a memória de 10 min (FR-008-02) cobre o caso comum de trocar de aba após entrar. P2: extensão de navegador que informa URL/estado da chamada.
- Navegador usando mic para outra coisa (ditado web, gravação) → só dispara com título de reunião (ou "qualquer chamada", que exclui navegadores).
- Teams mantém o mic aberto em pré-visualização da chamada → debounce + título/estado da janela; aceitável disparar um pouco antes.
- Múltiplas reuniões simultâneas → só uma gravação por vez; segundo toast oferece "Trocar para esta reunião".

## Notas técnicas

- `platform::MicUsageMonitor` emite `MicUsage { exe_path, pid?, in_use, since }`; `meeting::Detector` é uma máquina de estados pura alimentada por esses eventos + snapshots de janelas (`EnumWindows` + `GetWindowTextW` + `GetWindowThreadProcessId`) → testes com timelines simuladas.
- macOS (v1.0, implementado na T-117): **S1** = `kAudioHardwarePropertyProcessObjectList` (objetos de processo de áudio do `coreaudiod`, macOS 14.2+) com `kAudioProcessPropertyIsRunningInput` como equivalente das sessões de captura do Windows e `kAudioProcessPropertyPID` → `NSRunningApplication.bundleURL` → `.app` mais externo (helpers aninhados do Chrome atribuem ao `Google Chrome.app`); processos fora de qualquer bundle — Safari faz o áudio da chamada no `com.apple.WebKit.GPU`, um XPC de sistema — são atribuídos ao app _responsável_ via `responsibility_get_pid_responsible_for_pid` (mesma atribuição do Activity Monitor); fallback `proc_pidpath` para binários sem bundle; `since_ms` fica `None` (a API não expõe timestamp). **S2** = `CGWindowListCopyWindowInfo` (camada 0, `OptionOnScreenOnly|ExcludeDesktopElements`) com `kCGWindowOwnerPID` → mesmo mapeamento pid→`.app` e `kCGWindowName` como título — **títulos exigem permissão de Screen Recording** (a mesma do loopback de reunião; o monitor chama `CGRequestScreenCaptureAccess` uma vez quando encontra uso de mic com títulos bloqueados); sem ela, regras por exe (Zoom, Teams) seguem funcionando mas Meet em navegador não tem título para casar. Regras `builtin-mac-*` (migration 18) usam o nome do bundle (`zoom.us.app`, `Google Chrome.app`, `Safari.app`, …) que é o que as fontes reportam. O padrão de título do Meet (`^Meet\s*[-:]|meet\.google\.com`, migration 19) cobre os formatos `Meet - <code>` (legado) e `Meet: <code>` (atual).
