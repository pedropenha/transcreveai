# Qualidade da transcrição: Wispr Flow, Claude e o que fazer no Transcreve.ai

_Pesquisa de 2026-12-24; páginas e preços consultados nessa data. Complementa o [relatório de precisão de 2026-12-08](../relatorios/2026-12-08-precisao-da-transcricao.md), que tem as medições nos nossos áudios. Parte também do [ADR-0005](../adr/0005-transcricao-de-reuniao-por-bloco.md) e do resgate de idioma já implementado. Nenhum modelo foi baixado e nenhuma API foi chamada: os ganhos esperados são estimativas até a medição da seção 6._

## Resumo

- **O Wispr Flow soma quatro coisas:** modelo de voz próprio na nuvem (Canto-2, de 23/11/2026), vocabulário da pessoa entregue ao modelo durante o reconhecimento, contexto do app em foco e uma IA de texto que formata o resultado.
- **O Claude não divulga o modelo de voz que usa.** No Claude Code, o áudio vai para os servidores da Anthropic. No "quick write" do desktop, o app envia uma lista de palavras a reconhecer e o Claude limpa o texto por padrão.
- **O Transcreve.ai tem hoje só o modelo de voz, e um menor.** O Parakeet v3 não aceita indicação de idioma, o dicionário não chega a ele, não há contexto do app e a limpeza é por regras.
- **A melhor oportunidade é local e sem custo por uso.** A biblioteca que já usamos (`transcribe-cpp`) está na versão 0.2.4. As versões novas aceitam vocabulário no Parakeet e rodam o Cohere Transcribe 2.0, de dezembro de 2026, que aceita português fixo e tem o menor erro em português entre os modelos locais comparados.
- **Recomendação:** montar a medição, atualizar a biblioteca, comparar Parakeet Ultra e Cohere 2.0 nos nossos áudios e só então decidir. Depois, limpeza por IA opcional. Para nuvem com chave própria, começar pela Soniox.

## O que é novo em relação ao relatório de 08/12

O relatório anterior continua sendo a fonte das medições nos nossos áudios. Não refiz nenhuma. As conclusões centrais dele seguem de pé: o vocabulário deve entrar no reconhecimento, a IA de texto serve para formatar, e redução de ruído não ajuda.

| Tema                          | Em 08/12                                         | Agora                                                                                                           |
| ----------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| Modelo do Wispr               | Canto 1                                          | Canto-2, de 23/11/2026, com erro em português publicado (seção 1)                                               |
| Claude                        | Não coberto                                      | Modelo não divulgado; envia lista de palavras e limpa o texto (seção 2)                                         |
| Dicionário no Parakeet        | "Confirmar se as palavras chegam ao modelo"      | **Não chegam.** Só o Whisper as recebe (seção 3)                                                                |
| Vocabulário no reconhecimento | Exigia um segundo modelo ou o NeMo               | A própria `transcribe-cpp` faz isso a partir da 0.5.0 (seção 4.1)                                               |
| `parakeet-ultra`              | Fonte única                                      | Segunda medição confirma um ganho parecido em português; nada publicado sobre o vazamento de inglês (seção 4.1) |
| Modelo local com idioma fixo  | Whisper Turbo e Canary, ambos piores nos ditados | Surgiu o Cohere Transcribe 2.0, ainda não medido por nós (seção 4.1)                                            |
| Latência de nuvem             | Não encontrada                                   | Há medições de terceiros, nenhuma do Brasil, e nenhum serviço consultado documenta região no Brasil (seção 4.2) |
| Preços                        | ElevenLabs cerca de US$ 0,27/h                   | US$ 0,20/h, mais US$ 0,05/h com vocabulário. A Soniox entra na lista, a cerca de US$ 0,10/h                     |
| Blocos de reunião             | "Manter os cortes como estão"                    | Esse conselho diverge do ADR-0005, e o resgate não foi medido em blocos de 60 s (seção 3.1)                     |

## 1. Wispr Flow

### Fatos confirmados

**Modelo de voz**

- O Canto-2 foi anunciado em 23/11/2026. É dez vezes maior que o Canto-1. Arquitetura e tamanho absoluto não foram divulgados ([Wispr](https://wisprflow.ai/canto-2)).
- O treino do Canto usa correções feitas por usuários que autorizaram o uso dos dados ([Canto-1, 17/09/2026](https://wisprflow.ai/canto)).
- O vocabulário da pessoa é entregue ao modelo junto com o áudio. O acerto de termos difíceis (nomes, jargão) subiu de 41,2% para 69,2% entre as duas versões ([Wispr](https://wisprflow.ai/canto-2)).
- Em janeiro de 2026 a empresa descrevia um conjunto de modelos, com escolha do melhor por idioma ([Wispr](https://wisprflow.ai/research/supporting-languages)). Não está claro se isso continua com o Canto-2.

**Erro em português**, no teste interno da Wispr com áudio de usuários ([tabela 2](https://wisprflow.ai/canto-2)):

| Modelo                | Erro em português |
| --------------------- | ----------------- |
| Soniox v6             | **7,3%**          |
| Wispr Canto-2         | 7,8%              |
| OpenAI GPT Transcribe | 9,1%              |
| Meta Muse Transcribe  | 9,4%              |
| Deepgram Nova-3       | 11,2%             |
| Wispr Canto-1         | 11,5%             |
| AssemblyAI 3.6        | 12,0%             |
| Gemini 3.5 Live       | 19,7%             |

A página não diz se é português do Brasil ou de Portugal, nem quantos áudios havia por idioma. O teste foi feito pela própria Wispr. Ela aparece atrás de um concorrente, o que dá alguma credibilidade à tabela.

**IA de texto e infraestrutura**

- A limpeza usava modelos Llama ajustados, hospedados na Baseten sobre a AWS, com mais de 100 tokens em menos de 250 ms ([Baseten, sem data](https://www.baseten.co/resources/customers/wispr-flow/)).
- A meta era entregar o texto em até 700 ms depois do fim da fala: menos de 200 ms para a voz, menos de 200 ms para a IA de texto e até 200 ms de rede ([Wispr, 11/09/2025](https://wisprflow.ai/post/technical-challenges)). São metas; não achei medições publicadas.
- A transcrição ocorre sempre na nuvem ([controles de dados, 18/08/2026](https://wisprflow.ai/data-controls)).
- A central de confiança mostra AWS, Baseten, Vercel, OpenAI e Supabase como subprocessadores e cita a inclusão da Meta (Muse) e da Crustdata ([Wispr](https://trust.wispr.ai/)). A lista que consegui ler pode estar incompleta.

**Contexto e personalização**

- O nome do app em foco é sempre usado. O texto da janela ativa também pode ser usado para melhorar o acerto, e essa parte pode ser desligada ([controles de dados](https://wisprflow.ai/data-controls)).
- Uma palavra corrigida pelo usuário pode entrar sozinha no dicionário (mesma página).
- Cada ditado leva até 200 entradas de cada uma das quatro listas ([dicionário](https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary)).
- São mais de 100 idiomas. A Wispr recomenda escolher os idiomas à mão ([Wispr](https://wisprflow.ai/research/supporting-languages)).

### Inferências

- **Boa parte da vantagem percebida pode não ser reconhecimento puro.** O Canto-2 ainda erra 7,8% em português no teste deles. Nomes certos, pontuação, autocorreções resolvidas e espaços corretos pesam na impressão de qualidade. Esses 7,8% não podem ser comparados com os 5,7% que medimos nos nossos ditados: os áudios são outros.
- **Não conseguimos copiar o modelo**, mas dá para reproduzir a estrutura: vocabulário no reconhecimento, idioma fixo, contexto e formatação.

## 2. Ditado do Claude

### Fatos confirmados

| Onde                                                                                                               | O que a Anthropic declara                                                                                                                                                                                  |
| ------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Quick write no desktop](https://support.claude.com/en/articles/18981055-use-quick-write-in-claude-desktop) (beta) | Dita em outros apps, inclusive no Windows. Envia até 30 "palavras a reconhecer", as palavras ditadas e o tipo de app. O áudio não é armazenado.                                                            |
| [Anúncio do quick write](https://claude.com/changelog/dictate-with-quick-write) (17/12/2026)                       | A limpeza pelo Claude vem ligada por padrão.                                                                                                                                                               |
| [Claude Code](https://code.claude.com/docs/en/voice-dictation)                                                     | O áudio vai em tempo real para os servidores da Anthropic; nada é transcrito na máquina. Aceita português. O reconhecimento é ajustado para programação e recebe o nome do projeto e da branch como dicas. |
| [Celular](https://support.claude.com/en/articles/10065434-use-dictation-on-claude-mobile)                          | Aceita português, em beta. O áudio é apagado após a conversão.                                                                                                                                             |

### O que não é público

- **O modelo de voz e o fornecedor não são divulgados** em nenhuma página oficial que li. A [lista de subprocessadores](https://trust.anthropic.com/subprocessors) não aponta ninguém para transcrição; a ElevenLabs aparece só para gerar voz.
- **Indício não oficial:** um [relato de erro de 23/03/2026](https://github.com/anthropics/claude-code/issues/37953) traz um log do Claude Code com o parâmetro `stt_provider=deepgram-nova3`, atrás de uma chave de teste. Isso não prova o que é usado hoje, nem no desktop.
- Também não é dito qual modelo do Claude faz a limpeza, nem se o quick write aceita português.

**Inferência:** a vantagem do Claude sobre o nosso app provavelmente vem de modelo de voz em servidor, lista de palavras e limpeza por IA, a mesma combinação do Wispr. Não sabemos em qual dos três produtos o usuário notou a diferença.

## 3. O que o Transcreve.ai faz hoje

Máquina verificada: RTX 3050 Laptop com **6 GB** de VRAM, i5-13450HX, 32 GB de RAM. No momento da consulta, outros programas já ocupavam 4,2 GB da VRAM, e restavam cerca de 1,9 GB.

| Etapa         | Como funciona                                                                                                                                                        | Onde se perde qualidade                                                                                                                           |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Áudio         | Microfone convertido para 16 kHz mono. Não encontrei redução de ruído nem ajuste de volume                                                                           | Pouco provável. Redução de ruído piorou em testes publicados (relatório de 08/12)                                                                 |
| Corte de fala | Silero v4, limiar 0,3, com 450 ms antes e depois da fala no modo comum ([vad/mod.rs](../../src-tauri/src/audio_toolkit/vad/mod.rs))                                  | Pode cortar fim de frase dito baixo. Não medido                                                                                                   |
| Modelo        | Parakeet v3 é o padrão no onboarding em pt-BR ([setupFlow.ts](../../src/components/onboarding/setupFlow.ts)). Só há modelos locais                                   | **Alta.** O Parakeet ignora o idioma escolhido, e o português do treino é o europeu ([ficha](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)) |
| Resgate       | Se o texto sai em inglês, o Whisper Turbo refaz o trecho ([rescue.rs](../../src-tauri/src/managers/transcription/rescue.rs))                                         | Só age quando detecta inglês e em áudio de 1 s ou mais. Palavra errada em português passa                                                         |
| Vocabulário   | Só o Whisper recebe o dicionário ([inference.rs, linha 237](../../src-tauri/src/managers/transcription/inference.rs)). No Parakeet há uma correção aproximada depois | **Alta.** A correção ignora palavras com acento ([text.rs, linha 58](../../src-tauri/src/audio_toolkit/text.rs)) e usa Soundex, feito para inglês |
| Limpeza       | Regras: muletas, repetições, pontuação ([cleanup.rs](../../src-tauri/src/pipeline/cleanup.rs))                                                                       | **Média.** Não resolve "às 3, não, às 4", não faz listas e apaga repetição intencional ("muito muito bom")                                        |
| IA de texto   | Existe, mas vem desligada. O prompt padrão é em inglês e não recebe dicionário nem app ([settings.rs, linha 1269](../../src-tauri/src/settings.rs))                  | **Média.** A limpeza por IA da [F004](../../specs/features/004-text-pipeline/spec.md), com proteções, ainda está em aberto (T-051)                |
| Inserção      | Cola o texto sem espaço final por padrão                                                                                                                             | **Alta na percepção.** Dois ditados seguidos grudam. Tratado na [F014](../../specs/features/014-dictation-spacing/spec.md)                        |

A classificação "alta" ou "média" é avaliação minha. Três observações desta instalação:

- **O dicionário está vazio.** Nenhuma técnica de vocabulário ajuda enquanto ele não for preenchido, à mão ou pelo próprio app.
- **O problema principal não parece ser velocidade.** No log de 9 a 23/12, a transcrição de áudios de até 30 s levou 0,35 s na mediana e 0,57 s no percentil 90 (53 casos; o pior levou 6,7 s, sem causa identificada). Esse tempo cobre só o modelo, não o percurso da tecla até o texto inserido.
- **O resgate de idioma está em uso:** 11 trechos trocados e 1 mantido no mesmo log.

### 3.1 Reunião: resgate de idioma e blocos de 60 s

**Fatos, lidos no código e nos documentos**

- O [ADR-0005](../adr/0005-transcricao-de-reuniao-por-bloco.md) manda cada bloco de até 60 s inteiro ao modelo, e é assim que o código funciona ([spans.rs](../../src-tauri/src/meeting/live/spans.rs)). O motivo medido foi que cortar por fala perdia 15% das falas no Nemotron e criava frases em inglês nas bordas.
- O relatório de 08/12 mediu o contrário no Parakeet: com blocos de 60 s, o erro subiu de 20% para 32%. Ele recomenda "manter os cortes como estão".
- O ganho do resgate, de 40% para 10,5%, foi medido em **cortes curtos** de reunião.
- O detector avalia frase por frase, mas basta **uma** frase em inglês para o áudio inteiro da chamada ser refeito ([language_leak.rs](../../src-tauri/src/audio_toolkit/language_leak.rs)). O texto novo substitui o antigo por completo, se passar nas checagens de tamanho, alfabeto e idioma.

**Inferências**

- Em um bloco de 60 s, uma frase curta em inglês pode trocar um minuto de texto do Parakeet pelo do Whisper Turbo, que errou 52% nos trechos de reunião sem inglês. Isso pode piorar o bloco. Não foi medido.
- Os dois testes de bloco não se anulam. O do ADR contou falas perdidas e texto inventado; o de 08/12 comparou com referência revisada, em amostra pequena. Falta um teste com a mesma referência para as duas formas.
- Um modelo que aceite português fixo, como o Cohere 2.0, dispensaria o resgate e essa troca.

**O que fazer:** medir em blocos de 60 s três opções: Parakeet sem resgate, com o resgate atual e com resgate só do trecho em inglês. A terceira exige saber onde cada frase começa e termina no áudio. No ditado, em geral curto, o risco é menor.

## 4. Opções de melhoria

### 4.1 Modelos locais

Os erros abaixo foram publicados pelo mesmo avaliador (`handy-computer`), nas versões Q8_0 e no teste FLEURS, de fala lida. São comparáveis entre si. O número está nos metadados de cada ficha (campo `wer_fleurs_pt` do `README.md`) e não aparece na página renderizada.

| Modelo                                                                                      | Erro em pt | Download (GB)         | Português fixo                                    | Vocabulário na biblioteca | Situação para nós                                                                               |
| ------------------------------------------------------------------------------------------- | ---------- | --------------------- | ------------------------------------------------- | ------------------------- | ----------------------------------------------------------------------------------------------- |
| [Cohere Transcribe 2.0](https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf)   | **3,54%**  | 1,40 (Q4) a 2,35 (Q8) | Sim                                               | Não                       | Exige atualizar a biblioteca                                                                    |
| [Cohere 2.0 Nano](https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf)    | 4,16%      | 0,53                  | Sim                                               | Não                       | Idem; há [relato aberto](https://github.com/cjpais/Handy/issues/2648) de saída vazia no Windows |
| [Parakeet Ultra](https://huggingface.co/handy-computer/parakeet-ultra-gguf)                 | 4,16%      | 0,74                  | Não documentado                                   | Sim, a partir da 0.5      | Substituto direto do v3                                                                         |
| [Whisper Large v3 Turbo](https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf) | 4,17%      | 0,89                  | Sim                                               | Sim, já hoje              | Perdeu nos nossos ditados: 10% contra 5,7%                                                      |
| [Qwen3-ASR 1.7B](https://huggingface.co/handy-computer/Qwen3-ASR-1.7B-gguf)                 | 4,37%      | 1,52 (Q5) a 2,19 (Q8) | Sim no modelo original; a confirmar na biblioteca | Sim, na versão nova       | Já no catálogo, não medido                                                                      |
| [Canary 1B v2](https://huggingface.co/handy-computer/canary-1b-v2-gguf)                     | 4,50%      | 1,14                  | Sim                                               | Não                       | Descartado: 28% nos nossos ditados                                                              |
| [Parakeet v3](https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf) (atual)      | 4,96%      | 0,74                  | Não                                               | Sim, a partir da 0.5      | 5,7% nos nossos ditados                                                                         |
| [Nemotron 3.5](https://huggingface.co/handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf)  | 8,52%      | 0,75                  | Sim                                               | Não                       | Só faz sentido para texto ao vivo                                                               |

**Fala lida não prevê o nosso caso.** O Canary tem 4,5% nesse teste e 28% nos nossos ditados (amostra pequena). A tabela serve para escolher candidatos, não o vencedor.

**Memória de vídeo.** O Parakeet e o Turbo do resgate já somam 1,6 GB em arquivos. O Cohere 2.0 em Q4 ou Q5 (1,4 a 1,7 GB) só parece viável se substituir os dois, o que é plausível porque ele aceita português fixo. O consumo real é maior que o arquivo e precisa ser medido.

**Vocabulário no Parakeet.** A [documentação da biblioteca](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/prompting.md) descreve um reforço de termos durante o reconhecimento, presente desde a 0.5.0. Segundo ela, o reforço não inventa fala em silêncio. Não funciona no modo ao vivo. No Handy, há um [relato de regressão](https://github.com/cjpais/Handy/pull/2700) depois que a correção aproximada deixou de rodar junto: convém manter as duas.

**Parakeet Ultra.** É o Parakeet v3 retreinado pela Moondream em 22/09/2026, com a mesma arquitetura e o mesmo tamanho ([anúncio](https://moondream.ai/blog/introducing-parakeet-redux-and-ultra)).

- Em português, o erro caiu de 4,65% para 3,96% no [teste da própria Moondream](https://huggingface.co/moondream/parakeet-ultra). No teste do `handy-computer`, caiu de 4,96% para 4,16%. As duas fontes dão uma redução relativa de cerca de 15%, em fala lida.
- Com ruído de fundo, caiu de 6,72% para 5,82%. Em reuniões em inglês (AMI), de 10,86% para 9,77% (mesma ficha).
- O idioma continua sendo escolhido pelo modelo. Nem a ficha nem o anúncio falam de inglês indevido, então **o resgate continua necessário** até medirmos.

**Modelos ajustados para o Brasil**

- O [Parakeet TAGARELA](https://huggingface.co/alefiury/parakeet-tdt-0.6b-v3-ptBR-TAGARELA-onnx) relata 14,3% de erro em fala espontânea brasileira, contra 21,8% do Parakeet v3 e 23,4% do Whisper large-v3. É o maior ganho que encontrei para o nosso tipo de fala.
- Impedimento: o conjunto de treino foi liberado [só para pesquisa](https://arxiv.org/html/2603.15326v1). A ficha dos pesos indica CC-BY-4.0, mas distribuí-los no app exige esclarecer isso com os autores. Ela também não informa se há pontuação e maiúsculas.
- O [Nemotron pt-BR](https://huggingface.co/ottema/nemotron-3.5-asr-ptbr) produz texto sem pontuação, o que o descarta para ditado.

### 4.2 Nuvem com chave própria

O custo mensal é conta minha: 1 h de fala por dia, 22 dias, já com o adicional de vocabulário cobrado por hora, quando existe.

| Serviço                                                                               | Preço por hora (US$)                  | Vocabulário                                                                                    | Evidência em português                                                                                   | Custo/mês (US$) |
| ------------------------------------------------------------------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | --------------- |
| [Soniox](https://soniox.com/pricing)                                                  | ~0,10 por arquivo; ~0,12 ao vivo (v6) | [Até 8.000 tokens](https://docs.soniox.com/stt/concepts/context) de contexto, cobrados à parte | v6 com **7,3%**, o melhor da tabela da Wispr                                                             | 2 a 3           |
| [ElevenLabs Scribe v2/v3](https://elevenlabs.io/pricing/api)                          | 0,20 + 0,05                           | [Até 1.000 termos](https://elevenlabs.io/docs/overview/capabilities/speech-to-text)            | v2 com 2,83%, o menor que vi na [tabela multilíngue](https://arxiv.org/html/2510.06961v4)                | 5,50            |
| [OpenAI gpt-transcribe](https://developers.openai.com/api/docs/models/gpt-transcribe) | 0,27                                  | [Palavras-chave e contexto](https://developers.openai.com/api/docs/guides/speech-to-text)      | 9,1% na tabela da Wispr                                                                                  | 6               |
| [AssemblyAI STT-3.7](https://www.assemblyai.com/pricing)                              | 0,21 + 0,05                           | Até 1.000 termos                                                                               | Versão 3.6 com 12,0% na tabela da Wispr                                                                  | 5,70            |
| [Deepgram Nova-3](https://deepgram.com/pricing)                                       | 0,26 + 0,08                           | [500 tokens](https://developers.deepgram.com/docs/keyterm)                                     | 11,2% na tabela da Wispr; aceita [pt-BR](https://developers.deepgram.com/docs/models-languages-overview) | 7,40            |
| [Groq Whisper large-v3](https://console.groq.com/docs/speech-to-text)                 | 0,111                                 | 224 tokens                                                                                     | O Whisper Turbo, da mesma família, perdeu nos nossos ditados                                             | 2,40 ou mais    |

- **Groq** cobra no mínimo 10 s por envio, o que encarece ditados curtos.
- **Ponto a corrigir na [F003](../../specs/features/003-transcription-engines/spec.md):** ela sugere `gpt-4o-mini-transcribe`, `gpt-4o-transcribe` e `whisper-1`, que a OpenAI [desliga em 26/02/2027](https://developers.openai.com/api/docs/guides/speech-to-text). O candidato atual é o `gpt-transcribe`. A Soniox não está na spec.

**Latência.** O relatório anterior não tinha esse dado. O que existe mede coisas diferentes:

| Medição                                                                                                                                                                 | Resultado                                                                                                 | Limites                                                                   |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Envio do arquivo inteiro, [teste independente](https://github.com/charlesnchr/stt-benchmark) (fev/2026)                                                                 | Mediana: Groq Whisper Turbo 637 ms; Deepgram Nova-3 710 ms; OpenAI whisper-1 1.507 ms                     | Londres, frase em inglês de 5,7 s com voz sintética, poucas repetições    |
| Ao vivo, do fim da fala ao texto final, [Coval](https://www.coval.ai/blog/best-speech-to-text-providers-in-2026-independent-benchmarks-and-how-to-choose/) (28/10/2026) | Mediana e percentil 95: Soniox v5 37/70 ms; AssemblyAI 3.6 Pro 106/222 ms                                 | Inglês; exclui a conexão e a detecção de fim de fala; local não informado |
| Ao vivo, mesma ideia, [página da Soniox](https://soniox.com/benchmarks) (nov/2026)                                                                                      | Soniox v6 266/324 ms; Deepgram Nova-3 247/298 ms; ElevenLabs v2 281/348 ms; AssemblyAI 3.6 Pro 307/401 ms | Feita pelo fornecedor; local não informado                                |

- Para a mesma AssemblyAI, a mediana vai de 106 a 307 ms conforme a fonte. Só servem para comparar dentro da mesma tabela.
- **Nenhum dos seis serviços documenta região de processamento no Brasil ou na América do Sul**, nas páginas que li: [Soniox](https://docs.soniox.com/data-residency), [AssemblyAI](https://www.assemblyai.com/docs/streaming/endpoints-and-data-zones.md), [Deepgram](https://developers.deepgram.com/reference/regional-endpoints), [ElevenLabs](https://elevenlabs.io/docs/overview/administration/data-residency), [OpenAI](https://developers.openai.com/api/docs/guides/data-residency.md) e [Groq](https://console.groq.com/docs/your-data).
- **Inferência:** enviar o arquivo só depois da fala deve ser mais lento que o Parakeet local (0,35 s de mediana). Para competir em velocidade, a nuvem precisa receber o áudio **enquanto a pessoa fala**. Isso aumenta o esforço da T-014, que hoje prevê envio de arquivo. Em reuniões, a latência quase não importa.

### 4.3 Limpeza por IA

- **Serve para formatar, não para consertar reconhecimento.** Nos nossos áudios, a correção por Claude Haiku levou os ditados de 5,7% para 4,8% e não ajudou nas reuniões (relatório de 08/12). O ganho esperado está em autocorreções, listas, pontuação e tom.
- **Não usar o Claude Code para isso:** foram medidos 6 a 20 s por ditado. É preciso chamar uma API direta.
- **Custo muito baixo.** O [Claude Haiku 5.5](https://platform.claude.com/docs/en/about-claude/pricing) custa US$ 0,10 por milhão de tokens de entrada e US$ 0,50 de saída, cerca de US$ 0,0001 por ditado curto. O `gpt-oss-20b` na [Groq](https://console.groq.com/docs/models) custa US$ 0,17 e US$ 0,36, com velocidade declarada de 1.000 tokens por segundo. A latência real de ambos precisa ser medida.
- **Alternativa local:** o [Cohere 2.0](https://huggingface.co/CohereLabs/cohere-transcribe-2.0) tem um estilo "limpo" que remove muletas e recomeços no próprio reconhecimento. Falta testar em português.
- **IA de texto local na mesma placa** disputaria os poucos GB livres com o modelo de voz. Não recomendo nesta máquina.
- **Risco principal:** a IA trocar o sentido ou responder ao que foi ditado. As salvaguardas da F004 (FR-004-15), com volta ao texto original, são pré-requisito.

### 4.4 Contexto do app

O nome e a categoria do app podem orientar o tom com pouco risco, e a [F004](../../specs/features/004-text-pipeline/spec.md) já prevê isso. Ler o texto da janela, como o Wispr faz, esbarra na FR-004-14, que proíbe enviar conteúdo da tela. Um meio-termo é usar esse texto **só localmente**, para extrair nomes próprios e somá-los ao vocabulário do ditado. Isso é decisão de produto.

## 5. Comparação e prioridade

Ganho, esforço e confiança são estimativas minhas, com base nas fontes acima.

| #   | Opção                                                    | Esforço                         | Ganho esperado                               | Confiança | Faz sentido?                                       |
| --- | -------------------------------------------------------- | ------------------------------- | -------------------------------------------- | --------- | -------------------------------------------------- |
| 1   | Medição reproduzível (seção 6)                           | Baixo                           | Nenhum direto; evita decidir no escuro       | Alta      | **Sim, primeiro**                                  |
| 2   | Espaço entre ditados (F014)                              | Baixo/médio                     | Alto na percepção                            | Alta      | **Sim, spec em rascunho**                          |
| 3   | Atualizar `transcribe-cpp` de 0.2.4 para 0.6.0           | Médio                           | Habilita 4 e 6                               | Alta      | **Sim**                                            |
| 4   | Vocabulário no Parakeet, mantendo a correção atual       | Baixo após 3                    | Alto em nomes e jargão, se houver dicionário | Média     | **Sim**                                            |
| 5   | Testar Parakeet Ultra                                    | Baixo                           | Pequeno a médio                              | Média     | **Sim**                                            |
| 6   | Testar Cohere 2.0 com português fixo                     | Médio após 3                    | Médio a alto; pode dispensar o resgate       | Média     | **Sim, principal candidato**                       |
| 7   | Aceitar acentos na correção aproximada                   | Baixo                           | Médio para nomes em português                | Alta      | **Sim**                                            |
| 8   | Aprender termos com as correções do usuário              | Médio/alto                      | Alto com o tempo                             | Média     | **Sim, depois de 4**                               |
| 9   | Limpeza por IA opcional, com proteções                   | Médio                           | Alto na percepção                            | Média     | **Sim, com chave própria**                         |
| 10  | Nuvem com chave própria, começando pela Soniox           | Médio por arquivo; alto ao vivo | Potencialmente alto, sobretudo em reuniões   | Média     | **Sim, após medir 5 e 6**; reunião antes de ditado |
| 11  | Parakeet TAGARELA                                        | Médio                           | Potencialmente alto                          | Baixa     | Só se a licença for esclarecida                    |
| 12  | Trocar o padrão para Whisper Turbo ou Canary             | Baixo                           | Negativo nos nossos ditados                  | Média     | **Não**                                            |
| 13  | Redução de ruído, normalizar volume, juntar cortes       | Baixo                           | Nulo ou negativo                             | Média     | **Não**                                            |
| 14  | Voxtral ou outro modelo de 4B ou mais                    | Médio                           | Incerto                                      | Média     | **Não** com 6 GB compartilhados                    |
| 15  | Treinar modelo próprio                                   | Muito alto                      | Incerto                                      | Alta      | **Não**                                            |
| 16  | Medir o resgate em blocos de reunião de 60 s (seção 3.1) | Baixo para medir                | Evita possível piora; ganho incerto          | Média     | **Sim, junto com 1**                               |

Sobre o item 3: a versão 0.4 [mudou a interface](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/migrating-to-0.4.md) da biblioteca. O Handy já migrou, e as mudanças dele ([vocabulário](https://github.com/cjpais/Handy/pull/2284), [0.6.0](https://github.com/cjpais/Handy/pull/2635)) servem de referência para o cherry-pick seletivo do [ADR-0001](../adr/0001-fork-do-handy-como-base.md).

### Ordem recomendada

1. **Agora:** F014, conjunto de medição (com o resgate em blocos de 60 s) e acentos na correção aproximada. Enquanto isso, o usuário pode preencher o dicionário com 20 a 30 nomes e termos frequentes.
2. **Em seguida:** atualizar a biblioteca, ligar o vocabulário no Parakeet e medir quatro modelos: Parakeet v3, Parakeet Ultra, Cohere 2.0 e Qwen3-ASR 1.7B.
3. **Decidir o modelo padrão** pela regra da seção 6. Se nenhum vencer, manter o Parakeet v3 com vocabulário.
4. **Depois:** limpeza por IA opcional e um teste de nuvem com Soniox e ElevenLabs nos mesmos áudios.
5. **Por fim:** aprendizado de termos e perfis por app.

A limpeza por IA e a nuvem ficaram para a v1.1+ no [ADR-0002](../adr/0002-escopo-v1.md). Antecipá-las é decisão do usuário.

## 6. Como medir

### O que já existe

- `scripts/model-language-bench.ps1` compara modelos e calcula erro por palavra, inglês indevido e velocidade.
- Há 20 trechos com referência revisada, só nesta máquina: 5 ditados e 15 de reunião. Cinco ditados são poucos para escolher um modelo.
- **Ponto cego:** o cálculo atual troca pontuação por espaço antes de comparar ([TextMetrics.ps1](../../scripts/lib/TextMetrics.ps1)). "certo.Então" conta como certo, embora falte um espaço. Pontuação e maiúsculas também não são avaliadas.
- A transcrição de arquivo pela linha de comando não passa pelo corte de fala (VAD). Esse passo precisa ser testado no app.

### Conjunto de teste

60 ditados reais em pt-BR, de até 40 s, gravados uma vez e reaproveitados em todas as opções:

| Grupo                                  | Quantidade |
| -------------------------------------- | ---------- |
| Mensagens e e-mails espontâneos        | 20         |
| Termos técnicos e nomes próprios       | 15         |
| Autocorreções, listas, números e datas | 10         |
| Frases curtas, de até 5 s              | 10         |
| Fala baixa ou com ruído                | 5          |

A referência é escrita ouvindo o áudio, não corrigindo a saída de um modelo, para não favorecê-lo. São duas versões por áudio: **literal**, para avaliar o reconhecimento, e **ideal**, para avaliar o texto final. Os áudios ficam fora do git. Reservar 20 dos 60 para a confirmação final, sem usá-los em ajustes.

### Medidas

| Medida              | Como calcular                                                                                                             |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| Erro por palavra    | (trocas + faltas + sobras) ÷ palavras da referência, sem pontuação nem maiúsculas                                         |
| Erro de espaçamento | Alinhar os dois textos sem espaços e contar espaços que faltam ou sobram, por 100 palavras, sem remover a pontuação antes |
| Pontuação           | Precisão e cobertura (F1) de vírgula, ponto e interrogação, na posição correta                                            |
| Acerto de termos    | Termos do dicionário escritos corretamente ÷ termos falados. Contar também termos inseridos sem terem sido ditos          |
| Inglês indevido     | Percentual de ditados com trecho em inglês não falado                                                                     |
| Latência            | Do soltar da tecla ao texto inserido, mediana e percentil 90, com o modelo já carregado e sem carregar                    |
| Memória de vídeo    | Pico no `nvidia-smi`, com os programas de uso diário abertos                                                              |
| Preferência         | O usuário escolhe entre dois textos sem saber a origem, em 20 ditados                                                     |

O espaço **entre** dois ditados seguidos não aparece em áudios isolados. Ele exige um teste de inserção com pares de ditados, como prevê a F014.

### Regra de decisão

Trocar o padrão só se, nos mesmos áudios, a opção nova:

1. reduzir o erro por palavra em pelo menos 15% em termos relativos, com intervalo de confiança pareado de 95% que não inclua zero;
2. não piorar espaçamento, inglês indevido nem termos inventados;
3. ficar abaixo de 1 s no percentil 90 para áudios de até 30 s;
4. não falhar por falta de memória com os programas habituais abertos.

Os limites são propostas minhas. Medir uma mudança por vez: modelo, depois vocabulário, depois IA de texto.

**Comparação com Wispr e Claude:** o usuário dita o mesmo roteiro de 15 frases nos três apps, em sequência e com o mesmo microfone. Isso envia gravações de voz a esses serviços, então a decisão cabe ao usuário. A fala varia um pouco a cada repetição, e o resultado vale como indicação.

## 7. O que não foi possível confirmar

- Modelo e fornecedor de voz atuais do Claude, e se o quick write aceita português.
- Arquitetura do Canto-2, latência medida do Wispr e se os testes em português são do Brasil.
- Se a Wispr ainda usa Llama na limpeza. O estudo da Baseten não tem data.
- Consumo de memória e velocidade do Cohere 2.0 nesta placa, e o desempenho dele em fala espontânea brasileira.
- Se o Parakeet Ultra solta menos inglês que o v3 e se carrega na versão 0.2.4 da biblioteca.
- Latência das APIs a partir do Brasil. As medições publicadas são em inglês e não informam o local ou são de Londres.
- Se o resgate de idioma ajuda ou atrapalha em blocos de reunião de 60 s.
- Se a licença do Parakeet TAGARELA permite uso no app.
- O ganho real de qualquer opção na voz do usuário.
