# Precisão da transcrição em pt-BR: como outros produtos fazem e o que vale para o Transcreve.ai

_Gerado em 2026-12-08. Três frentes de pesquisa na web (cerca de 160 consultas e páginas lidas) mais medições próprias. Confiança: média. As páginas de fornecedores quase nunca detalham o pipeline; o que é sólido vem de código aberto, artigos e fichas de modelos._

## Resumo

- Os líderes de ditado (Wispr Flow, Aqua Voice) **não consertam o texto depois com uma IA**. Eles usam um modelo de voz próprio, em servidor, que já recebe o vocabulário e o contexto da pessoa. A IA de texto só formata, em menos de 250 ms.
- O inglês no meio do português é um **defeito conhecido e sem correção oficial do Parakeet v3**: o modelo não aceita indicação de idioma.
- Os apps de reunião comerciais (Granola, Notion, Fireflies) **transcrevem na nuvem** com fornecedores especializados. Nenhum deles depende de modelo local.
- Nas nossas medições, o Parakeet v3 continua sendo o melhor modelo local em português. Três recomendações comuns da literatura (juntar trechos em 30 s, normalizar volume, corrigir com IA) **não melhoraram** o resultado nos nossos áudios.
- O que tem ganho medido ou bem documentado: refazer só os trechos em inglês com um modelo de idioma fixo; levar o dicionário para dentro do reconhecimento; aprender termos com as correções do usuário; e oferecer transcrição na nuvem para reuniões.

## 1. Como os apps de ditado chegam em "quase nunca erra e é rápido"

| Produto            | Reconhecimento de voz                                                                    | IA de texto                                                                                                        | Dicionário e contexto                                                                                                                                                                                                                                                    |
| ------------------ | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Wispr Flow         | Nuvem, modelo próprio "Canto 1" ([fonte única](https://wisprflow.ai/canto-1-results))    | Llama ajustado, 100+ tokens em menos de 250 ms ([Baseten](https://www.baseten.co/resources/customers/wispr-flow/)) | O reconhecimento é condicionado ao locutor, ao contexto e ao histórico ([post técnico](https://wisprflow.ai/post/technical-challenges)); dicionário manual e correções ([docs](https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary)) |
| Aqua Voice         | Nuvem, modelo próprio "Avalon" ([guia](https://aquavoice.com/guide/how-to-use-avalon))   | Não encontrado                                                                                                     | Dicionário e instruções personalizadas                                                                                                                                                                                                                                   |
| Superwhisper       | Local (Whisper, Parakeet) ou nuvem ([docs](https://superwhisper.com/docs/llms-full.txt)) | Opcional, com chave própria                                                                                        | O vocabulário vai como prompt para o modelo de voz; recomenda fixar o idioma                                                                                                                                                                                             |
| VoiceInk           | Local (Whisper, Parakeet) ([docs](https://tryvoiceink.com/llms.txt))                     | Opcional                                                                                                           | Aprende sozinho: observa as edições por cerca de 1 minuto e propõe termos após 1 a 3 repetições ([docs](https://tryvoiceink.com/docs/auto-learn-dictionary.md))                                                                                                          |
| Handy (nossa base) | Local                                                                                    | Opcional                                                                                                           | Palavras personalizadas como dica ao modelo, ou correção aproximada depois                                                                                                                                                                                               |

- **Orçamento de tempo do Wispr:** 700 ms após a fala terminar, divididos em reconhecimento (menos de 200 ms), IA (menos de 200 ms) e rede (até 200 ms) ([post técnico](https://wisprflow.ai/post/technical-challenges)).
- **Troca de idioma:** o próprio Wispr cita a mistura de idiomas como problema difícil e não resolvido (mesmo post).
- **Parakeet com vocabulário:** a FluidAudio roda um segundo modelo pequeno (Parakeet CTC 110M) como detector de termos e reavalia a saída: 99,3% de precisão e 85,2% de cobertura, até cerca de 100 termos ([docs](https://docs.fluidinference.com/asr/custom-vocabulary.md)). O NeMo tem reforço de frases por GPU, com ganho de 7 a 28 pontos no acerto de termos e custo de 2 a 5% em velocidade ([artigo](https://arxiv.org/html/2508.07014v2)).

## 2. Por que o Parakeet v3 escreve inglês

- A ficha do modelo confirma: o idioma é detectado sozinho, sem prompt ([ficha](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)).
- Na discussão do NeMo sobre exatamente isso, usuários relatam que o modelo "não tem nenhuma entrada de idioma" e erra em frases curtas; a NVIDIA não respondeu ([discussão, fonte única](https://github.com/NVIDIA-NeMo/Speech/discussions/14620)).
- Um teste independente achou inglês em até 31,3% das falas espontâneas em francês, contra 0% do Whisper com idioma fixo ([fonte única](https://thoth-app.com/blog/2026-05-19-parakeet-language-drift/)). Bate com os nossos 24 a 30%.
- Os dados de treino em português do Parakeet são de Portugal (ficha do modelo).
- Não encontramos nenhuma forma documentada de mascarar o vocabulário para um idioma só.

## 3. Como os apps de reunião fazem

| Produto             | Reconhecimento                                                                                                 | Observações                                                                                                                                                                  |
| ------------------- | -------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Granola             | Nuvem ("como Deepgram e Assembly"), em tempo real ([segurança](https://www.granola.ai/security))               | Microfone = "eu", sistema = "eles"; lista de jargões enviada ao modelo de voz ([docs](https://docs.granola.ai/help-center/customising-granola/customising-transcription.md)) |
| Notion              | AssemblyAI ([privacidade](https://www.notion.com/help/ai-meeting-notes-security-and-privacy))                  | Tempo real                                                                                                                                                                   |
| Krisp               | Modelo próprio no dispositivo ([blog](https://krisp.ai/blog/krisps-ai-meeting-assistant-transcription-notes/)) |                                                                                                                                                                              |
| Hyprnote            | Nuvem (Soniox, Deepgram) ou local ([repo](https://github.com/fastrepl/hyprnote))                               | Tem cancelamento de eco próprio em ONNX                                                                                                                                      |
| Meetily, Screenpipe | Local (Whisper, Parakeet)                                                                                      | Refazem a transcrição depois da reunião com outro modelo                                                                                                                     |

- **Eco:** quando o som do alto-falante vaza para o microfone, o cancelamento de eco reduziu o erro em mais de 70% num estudo ([Interspeech 2025, fonte única, óculos inteligentes](https://www.isca-archive.org/interspeech_2025/lin25b_interspeech.pdf)). O Transcreve.ai não tem cancelamento de eco.
- **Redução de ruído piora:** aumentou o erro em 40 de 40 configurações testadas, inclusive com Parakeet ([artigo](https://arxiv.org/html/2512.17562v1)). O Transcreve.ai não aplica, e deve continuar assim.
- **Correção por IA com título e participantes da reunião:** não encontramos nenhum produto que documente isso.
- **Referência de dificuldade:** num teste do próprio fornecedor com 10 h de áudio difícil em português, o Whisper large-v3 teve 16,6% de erro e os serviços especializados de 5 a 12% ([Soniox, 2023](https://media.soniox.com/SonioxPortugueseBenchmarks2023.pdf)). Os nossos 21% em reunião estão na faixa esperada para modelo local em áudio difícil.

## 4. Modelos e nuvem em português (fala lida)

| Modelo ou serviço                  | Erro em pt | Fonte                                                       |
| ---------------------------------- | ---------- | ----------------------------------------------------------- |
| ElevenLabs Scribe v2 (nuvem)       | 2,83%      | [Open ASR Leaderboard](https://arxiv.org/html/2510.06961v4) |
| AssemblyAI Universal-3 Pro (nuvem) | 3,63%      | idem                                                        |
| Whisper large-v3                   | 4,96%      | idem                                                        |
| Parakeet TDT v3                    | 6,16%      | idem                                                        |
| Canary 1B v2                       | 6,33%      | idem                                                        |

- Preços por hora de áudio: Groq Whisper large-v3 US$ 0,11; AssemblyAI US$ 0,21; Deepgram Nova-3 US$ 0,26; ElevenLabs Scribe v2 cerca de US$ 0,27; OpenAI de US$ 0,18 a 0,36 (páginas de preço de cada um, dezembro de 2026).
- Nenhum modelo local tem vantagem publicada grande o bastante para explicar a diferença entre ditado e reunião. A diferença vem das condições do áudio.
- Candidato local ainda não medido: `parakeet-ultra`, um Parakeet v3 retreinado, com 3,96% contra 4,65% em português ([fonte única](https://huggingface.co/DictionLabs/parakeet-ultra)).

## 5. Correção por IA: a literatura confirma a nossa medição

- Ajuda modelos fracos e piora os fortes: Whisper Tiny foi de 8,51% para 6,65%, mas o large-v3 piorou de 3,11% para 3,34% ([artigo](https://arxiv.org/html/2407.21414v1)).
- Com uma única hipótese de texto pode piorar (6,90% para 8,25%); com as 5 melhores hipóteses melhora pouco (6,64%) ([artigo](https://arxiv.org/html/2307.04172v1)).

## 6. O que medimos nos nossos áudios

Taxa de erro por palavra em 20 trechos com referência revisada à mão (5 ditados e 15 cortes de uma reunião). Amostra pequena: a direção é confiável, os números exatos não.

| Configuração                                        | Ditados | Reunião sem inglês | Reunião com inglês |
| --------------------------------------------------- | ------- | ------------------ | ------------------ |
| Parakeet v3 (hoje)                                  | 5,7%    | 21%                | 40%                |
| Parakeet + Whisper Turbo só nos trechos em inglês   | 4,6%    | 20%                | 10,5%              |
| Whisper Turbo fixado em `pt`                        | 10%     | 52%                | 25%                |
| Canary 1B v2 fixado em `pt`                         | 28%     | 135%               | 28%                |
| Parakeet + correção por Claude Haiku com dicionário | 4,8%    | 21%                | 39%                |

Recomendações da literatura que testamos e **não** funcionaram aqui:

| Técnica                                                                          | Resultado no Parakeet                                                                         |
| -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| Juntar cortes em pedaços de até 28 s                                             | Piorou: 20% para 27,5% (no Whisper Turbo melhorou de 50% para 39%, ainda pior que o Parakeet) |
| Blocos inteiros de 60 s                                                          | Piorou: 20% para 32%                                                                          |
| Normalizar o volume (a reunião é gravada cerca de 10 dB mais baixa que o ditado) | Sem efeito claro: 13,7% para 13,1% no conjunto                                                |

Limite do teste de junção: os cortes foram colados com 0,3 s de silêncio entre eles, sem a sobreposição de 1 s que a receita da NVIDIA usa ([artigo](https://arxiv.org/html/2509.14128v2)).

## Recomendações

### Ditado

1. **Refazer com Whisper Turbo só quando o texto sair em inglês.** Ganho medido nos trechos afetados: de 40% para 10,5%. O ditado normal não fica mais lento.
2. **Dicionário dentro do reconhecimento.** Primeiro confirmar se as palavras do dicionário chegam de fato ao Parakeet; depois avaliar o reforço de termos (detector CTC ou reforço de frases). É a técnica que os líderes usam.
3. **Aprender termos com as correções do usuário**, como VoiceInk, Willow e Wispr.
4. **Testar o `parakeet-ultra`** como substituto direto.
5. **IA de texto só para formatação**, e nunca pelo Claude Code no ditado (6 a 20 s medidos).

### Reunião

1. **O mesmo refazer por idioma** dos trechos em inglês.
2. **Oferecer transcrição na nuvem com chave própria** e medir Scribe v2, AssemblyAI e Groq nas mesmas referências. É o que Granola e Notion fazem, e o único caminho com evidência de reduzir muito o erro.
3. **Verificar se há eco** do alto-falante no microfone antes de investir em cancelamento de eco.
4. **Manter os cortes como estão** e não adicionar redução de ruído.

## O que não foi encontrado

- Detalhes de pré-processamento de áudio de Granola, Otter, Fireflies e Fathom.
- Taxa de erro independente em reuniões em português do Brasil.
- Latência dos serviços de nuvem.
- Efeito de ganho automático de volume em modelos atuais.

## Método

Três agentes de pesquisa em paralelo (apps de ditado; apps de reunião; técnicas e modelos), com cada afirmação ligada à fonte e marcação de "fonte única" quando só uma fonte sustenta o dado. Medições locais feitas com `scripts/model-language-bench.ps1` em uma RTX 3050 6 GB.
