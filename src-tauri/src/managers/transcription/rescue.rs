//! Resgate de idioma: quando o motor principal escreve inglês e se esperava
//! outro idioma, o mesmo trecho é retranscrito por um segundo motor que
//! respeita o idioma (Whisper Large v3 Turbo) e o texto resgatado substitui o
//! original.
//!
//! Por que existe: o Parakeet v3 é o modelo local mais preciso em português,
//! mas não aceita indicação de idioma. Medido em 20 trechos revisados à mão:
//! nos trechos em que o inglês vazou, o erro cai de 40% para 10,5% com o
//! resgate, sem custo no ditado normal (o segundo motor só roda quando o
//! vazamento é detectado). Ver `docs/relatorios/2026-12-08-precisao-da-transcricao.md`.
//!
//! O motor de resgate fica carregado **ao lado** do principal (slot próprio),
//! para não pagar uma troca de modelo a cada trecho. Tudo aqui é fail-open:
//! qualquer falha devolve a transcrição original.

use super::engine::persisted_backend_and_device;
use super::hallucination::{filter_spans, overall_rms, PhantomSpan};
use super::language::transcribe_cpp_run_plan;
use super::postprocess::post_process_transcription_text;
use super::prompt::build_initial_prompt;
use super::{panic_payload_message, TranscriptionManager};
use crate::audio_toolkit::language_leak::{
    base_code, english_leaked, expected_language, ExpectedLanguage,
};
use crate::audio_toolkit::OutputLanguageEvidence;
use crate::settings::{AppSettings, ModelUnloadTimeout};
use crate::stt::types::{SttOptions, Transcript};
use anyhow::{anyhow, Context, Result};
use log::{debug, info, warn};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Instant;
use transcribe_cpp::{Model, ModelOptions, RunExtension, RunOptions, Session, WhisperRunOptions};

/// Prefixo dos ids (`"{repo}/{arquivo}"`) do modelo de resgate no catálogo —
/// qualquer quantização baixada serve.
const RESCUE_MODEL_PREFIX: &str = "handy-computer/whisper-large-v3-turbo-gguf/";
/// Abaixo disto o Whisper tende a inventar texto ("Obrigado.", "E aí.");
/// interjeições curtas ficam como o motor principal as escreveu.
const MIN_RESCUE_AUDIO_SECS: f64 = 1.0;
/// O texto resgatado pode ter no máximo este múltiplo das palavras do
/// original; acima disso o Whisper está inventando frases sobre ruído (medido:
/// "Yeah, because" virou 20 palavras).
const MAX_RESCUE_GROWTH: usize = 3;
/// Último ponto de código das letras latinas (Latin Extended-B). Texto
/// resgatado com letras fora disso ("정", "커플") é alucinação do Whisper.
const LAST_LATIN_LETTER: u32 = 0x024F;
const SAMPLE_RATE_HZ: u32 = 16_000;

struct LoadedRescue {
    model_id: String,
    session: Session,
}

/// Estado do resgate, compartilhado entre os clones do manager.
#[derive(Default)]
pub(super) struct RescueState {
    engine: Mutex<Option<LoadedRescue>>,
    /// Descarga pedida enquanto o motor estava em uso; atendida ao fim do uso.
    unload_requested: AtomicBool,
    /// A carga falhou nesta execução (memória de vídeo, arquivo): não insistir
    /// a cada trecho.
    load_failed: AtomicBool,
    download_requested: AtomicBool,
}

impl RescueState {
    fn lock_engine(&self) -> MutexGuard<'_, Option<LoadedRescue>> {
        self.engine.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Libera o motor de resgate (acompanha a descarga do motor principal).
    /// Nunca espera: se o motor está no meio de um resgate, a descarga fica
    /// marcada e acontece quando ele terminar.
    pub(super) fn unload(&self) {
        match self.engine.try_lock() {
            Ok(mut engine) => *engine = None,
            Err(TryLockError::Poisoned(poisoned)) => *poisoned.into_inner() = None,
            Err(TryLockError::WouldBlock) => self.unload_requested.store(true, Ordering::Release),
        }
    }
}

/// Insumos da decisão de resgatar — só dados, para a regra ser testável.
struct RescueRequest<'a> {
    text: &'a str,
    requested_language: Option<&'a str>,
    app_language: &'a str,
    translate_to_english: bool,
    audio_secs: f64,
}

/// Decide se vale retranscrever: devolve o idioma esperado quando sim.
fn plan_rescue(request: &RescueRequest<'_>) -> Option<ExpectedLanguage> {
    if request.translate_to_english || request.audio_secs < MIN_RESCUE_AUDIO_SECS {
        return None;
    }
    let expected = expected_language(request.requested_language, request.app_language)?;
    english_leaked(request.text, &expected.code).then_some(expected)
}

/// O que a detecção de idioma por áudio do segundo motor diz sobre o trecho,
/// quando o idioma esperado foi só deduzido da interface.
#[derive(Debug, PartialEq, Eq)]
enum AutoDetection {
    /// Ouviu o idioma esperado: o texto desta rodada já serve.
    Expected,
    /// Ouviu inglês de verdade: o texto original estava certo.
    SpokenEnglish,
    /// Outro idioma ou nada. Em áudio baixo ou com muito silêncio a detecção
    /// erra (medido: "ru" para 25 s de português) — vale refazer com o idioma
    /// esperado forçado.
    Unclear,
}

fn classify_detection(expected_code: &str, detected_language: Option<&str>) -> AutoDetection {
    match detected_language.map(base_code).as_deref() {
        Some(detected) if detected == expected_code => AutoDetection::Expected,
        Some("en") => AutoDetection::SpokenEnglish,
        _ => AutoDetection::Unclear,
    }
}

/// O texto resgatado só substitui o original quando parece fala de verdade no
/// idioma esperado. Em trechos de ruído o Whisper devolve uma palavra solta
/// ("bem", "Now") ou outro alfabeto; nesses casos o original fica.
fn rescue_is_usable(expected_code: &str, original: &str, rescued: &str) -> bool {
    let rescued_words = rescued.split_whitespace().count();
    let original_words = original.split_whitespace().count();
    let latin_only = rescued
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| u32::from(c) <= LAST_LATIN_LETTER);
    rescued_words > 0
        && rescued_words * 2 >= original_words
        && rescued_words <= original_words * MAX_RESCUE_GROWTH
        && latin_only
        && !english_leaked(rescued, expected_code)
}

#[derive(Debug, PartialEq, Eq)]
enum RescueModel {
    Ready(String),
    /// Não está no disco: baixar este id em segundo plano.
    Missing(String),
    Unavailable,
}

/// Escolhe o modelo de resgate entre `(id, baixado, baixando)`.
fn pick_rescue_model<'a>(models: impl IntoIterator<Item = (&'a str, bool, bool)>) -> RescueModel {
    let candidates: Vec<_> = models
        .into_iter()
        .filter(|(id, _, _)| id.starts_with(RESCUE_MODEL_PREFIX))
        .collect();
    if let Some((id, _, _)) = candidates.iter().find(|(_, ready, busy)| *ready && !*busy) {
        return RescueModel::Ready(id.to_string());
    }
    if candidates.iter().any(|(_, _, busy)| *busy) {
        return RescueModel::Unavailable;
    }
    match candidates.first() {
        Some((id, _, _)) => RescueModel::Missing(id.to_string()),
        None => RescueModel::Unavailable,
    }
}

/// Opções da rodada de resgate + os idiomas do modelo. `language` forçado, ou
/// `None` para a detecção por áudio do próprio Whisper.
fn rescue_run_options(
    session: &Session,
    language: Option<&str>,
    opts: &SttOptions,
) -> Result<(RunOptions, Vec<String>)> {
    let model = session.model();
    let caps = model.capabilities();
    let plan = transcribe_cpp_run_plan(
        false,
        language.unwrap_or("auto"),
        &caps.languages,
        caps.supports_translate,
    );
    if let (Some(language), None) = (language, plan.language.as_ref()) {
        return Err(anyhow!(
            "rescue model does not advertise language '{language}'"
        ));
    }
    let family = (model.arch() == "whisper" && !opts.vocabulary_hints.is_empty()).then(|| {
        RunExtension::Whisper(WhisperRunOptions {
            initial_prompt: build_initial_prompt(&opts.vocabulary_hints),
            ..Default::default()
        })
    });
    let run_options = RunOptions {
        task: plan.task,
        language: plan.language,
        target_language: plan.target_language,
        family,
        ..Default::default()
    };
    Ok((run_options, caps.languages))
}

struct RescueRun {
    text: String,
    detected_language: Option<String>,
}

impl TranscriptionManager {
    /// Devolve `transcript` como veio, ou o texto resgatado quando o inglês
    /// vazou e o segundo motor produziu o idioma esperado.
    pub(super) fn rescue_language_leak(
        &self,
        audio: &[f32],
        opts: &SttOptions,
        settings: &AppSettings,
        transcript: Transcript,
    ) -> Transcript {
        let Some(expected) = self.rescue_plan(audio, opts, settings, &transcript) else {
            return transcript;
        };
        let Some(model_id) = self.ready_rescue_model() else {
            return transcript;
        };

        let started = Instant::now();
        let outcome = self.rescued_text(
            audio,
            &model_id,
            &expected,
            &transcript.text,
            opts,
            settings,
        );
        if settings.model_unload_timeout == ModelUnloadTimeout::Immediately {
            self.rescue.unload();
        }
        let elapsed_ms = started.elapsed().as_millis() as u32;
        match outcome {
            Ok(Some(text)) => Transcript {
                text,
                language: Some(expected.code),
                // O texto mudou: os segmentos do motor principal não valem mais.
                segments: Vec::new(),
                provider_latency_ms: transcript.provider_latency_ms.saturating_add(elapsed_ms),
            },
            Ok(None) => transcript,
            Err(error) => {
                warn!("Language rescue failed, keeping the original text: {error:#}");
                transcript
            }
        }
    }

    /// O texto resgatado, ou `None` quando o original deve ficar.
    ///
    /// Idioma explícito: uma rodada com o idioma forçado. Idioma deduzido da
    /// interface: primeiro uma rodada em detecção automática, para não
    /// "traduzir" quem ditou em inglês de propósito; só quando a detecção não
    /// conclui é que o idioma esperado é forçado.
    fn rescued_text(
        &self,
        audio: &[f32],
        model_id: &str,
        expected: &ExpectedLanguage,
        original: &str,
        opts: &SttOptions,
        settings: &AppSettings,
    ) -> Result<Option<String>> {
        let mut run =
            self.run_rescue(audio, model_id, expected, expected.explicit, opts, settings)?;
        if !expected.explicit {
            let detection = classify_detection(&expected.code, run.detected_language.as_deref());
            debug!(
                "Language rescue: audio detection {:?} ({:?})",
                detection, run.detected_language
            );
            match detection {
                AutoDetection::Expected => {}
                AutoDetection::SpokenEnglish => return Ok(None),
                AutoDetection::Unclear => {
                    run = self.run_rescue(audio, model_id, expected, true, opts, settings)?;
                }
            }
        }
        let usable = rescue_is_usable(&expected.code, original, &run.text);
        info!(
            "Language rescue ({} expected, explicit={}): {}",
            expected.code,
            expected.explicit,
            if usable { "replaced" } else { "kept original" }
        );
        Ok(usable.then_some(run.text))
    }

    /// O idioma esperado, quando este trecho deve ser retranscrito.
    fn rescue_plan(
        &self,
        audio: &[f32],
        opts: &SttOptions,
        settings: &AppSettings,
        transcript: &Transcript,
    ) -> Option<ExpectedLanguage> {
        if self.rescue.load_failed.load(Ordering::Relaxed) {
            return None;
        }
        let expected = plan_rescue(&RescueRequest {
            text: &transcript.text,
            requested_language: opts.language.as_deref(),
            app_language: &settings.app_language,
            translate_to_english: settings.translate_to_english,
            audio_secs: audio.len() as f64 / f64::from(SAMPLE_RATE_HZ),
        })?;
        // O próprio modelo de resgate como principal já respeita o idioma.
        let primary_is_rescue_model = self
            .get_current_model()
            .is_some_and(|id| id.starts_with(RESCUE_MODEL_PREFIX));
        (!primary_is_rescue_model).then_some(expected)
    }

    /// O id do modelo de resgate pronto no disco; quando falta, dispara o
    /// download em segundo plano e devolve `None`.
    fn ready_rescue_model(&self) -> Option<String> {
        let models = self.model_manager.get_available_models();
        let picked = pick_rescue_model(
            models
                .iter()
                .map(|m| (m.id.as_str(), m.is_downloaded, m.is_downloading)),
        );
        match picked {
            RescueModel::Ready(id) => Some(id),
            RescueModel::Missing(id) => {
                self.request_rescue_download(id);
                None
            }
            RescueModel::Unavailable => None,
        }
    }

    /// Uma transcrição no motor de resgate, carregando-o na primeira vez.
    fn run_rescue(
        &self,
        audio: &[f32],
        model_id: &str,
        expected: &ExpectedLanguage,
        force_language: bool,
        opts: &SttOptions,
        settings: &AppSettings,
    ) -> Result<RescueRun> {
        let mut slot = self.rescue.lock_engine();
        if slot.as_ref().map(|loaded| loaded.model_id.as_str()) != Some(model_id) {
            // Solta o anterior antes de carregar o novo (pico de memória).
            *slot = None;
            let loaded = self.load_rescue(model_id, settings).inspect_err(|_| {
                self.rescue.load_failed.store(true, Ordering::Relaxed);
            })?;
            *slot = Some(loaded);
        }
        let Some(loaded) = slot.as_mut() else {
            return Err(anyhow!("rescue engine slot is empty after load"));
        };

        let language = force_language.then_some(expected.code.as_str());
        let (run_options, model_languages) = rescue_run_options(&loaded.session, language, opts)?;
        let session = &mut loaded.session;
        let outcome = catch_unwind(AssertUnwindSafe(|| session.run(audio, &run_options)));
        let unload_requested = self.rescue.unload_requested.swap(false, Ordering::AcqRel);
        if outcome.is_err() || unload_requested {
            // Pânico deixa o motor em estado desconhecido; recarrega no próximo uso.
            *slot = None;
        }
        drop(slot);
        let transcription = outcome
            .map_err(|payload| {
                anyhow!(
                    "rescue engine panicked: {}",
                    panic_payload_message(payload.as_ref())
                )
            })?
            .map_err(|e| anyhow!("rescue transcription failed: {e}"))?;

        let detected_language = transcription.language;
        let spans: Vec<PhantomSpan> = transcription
            .segments
            .into_iter()
            .map(|s| PhantomSpan::new(s.t0_ms, s.t1_ms, s.text))
            .collect();
        let raw = if spans.is_empty() {
            transcription.text
        } else {
            filter_spans(&spans, audio, SAMPLE_RATE_HZ)
        };
        let evidence = if expected.explicit {
            OutputLanguageEvidence::UserSelected(expected.code.clone())
        } else {
            OutputLanguageEvidence::ModelDetected(expected.code.clone())
        };
        // `true`: as dicas de vocabulário já foram como prompt ao Whisper.
        let text = post_process_transcription_text(
            raw,
            settings,
            true,
            &evidence,
            &model_languages,
            overall_rms(audio),
        );
        Ok(RescueRun {
            text,
            detected_language,
        })
    }

    fn load_rescue(&self, model_id: &str, settings: &AppSettings) -> Result<LoadedRescue> {
        let load_start = Instant::now();
        let model_path = self
            .model_manager
            .get_model_path(model_id)
            .with_context(|| format!("rescue model '{model_id}' has no usable file"))?;
        let (backend, device) = persisted_backend_and_device(settings);
        let model = Model::load_with(&model_path, &ModelOptions { backend, device })
            .map_err(|e| anyhow!("failed to load rescue model '{model_id}': {e}"))?;
        let bound_backend = model.backend().to_string();
        let session = model
            .session()
            .map_err(|e| anyhow!("failed to open a session on rescue model '{model_id}': {e}"))?;
        info!(
            "Loaded language-rescue model '{}' on '{}' in {}ms",
            model_id,
            bound_backend,
            load_start.elapsed().as_millis()
        );
        Ok(LoadedRescue {
            model_id: model_id.to_string(),
            session,
        })
    }

    /// Autocorreção: o modelo de resgate não está no disco, então o app o
    /// baixa sozinho em segundo plano (uma tentativa por execução). Os
    /// próximos trechos com vazamento já o encontram pronto.
    fn request_rescue_download(&self, model_id: String) {
        if self.rescue.download_requested.swap(true, Ordering::AcqRel) {
            return;
        }
        info!("Language-rescue model '{model_id}' is missing; downloading it in the background");
        let model_manager = Arc::clone(&self.model_manager);
        tauri::async_runtime::spawn(async move {
            match model_manager.download_model(&model_id).await {
                Ok(()) => debug!("Language-rescue model '{model_id}' downloaded"),
                Err(error) => warn!("Language-rescue model download failed: {error:#}"),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH_LEAK: &str = "I would mandate a project for you to bash it. Perfect.";
    const PORTUGUESE: &str = "Eu vou te enviar um arquivo para você poder abrir. Combinado.";

    fn request(text: &str) -> RescueRequest<'_> {
        RescueRequest {
            text,
            requested_language: None,
            app_language: "pt-BR",
            translate_to_english: false,
            audio_secs: 5.0,
        }
    }

    fn expected(explicit: bool) -> ExpectedLanguage {
        ExpectedLanguage {
            code: "pt".to_string(),
            explicit,
        }
    }

    #[test]
    fn plans_a_rescue_when_english_leaks_into_a_portuguese_interface() {
        assert_eq!(plan_rescue(&request(ENGLISH_LEAK)), Some(expected(false)));
    }

    #[test]
    fn plans_an_explicit_rescue_when_the_language_was_chosen() {
        let request = RescueRequest {
            requested_language: Some("pt"),
            app_language: "en",
            ..request(ENGLISH_LEAK)
        };
        assert_eq!(plan_rescue(&request), Some(expected(true)));
    }

    #[test]
    fn skips_text_already_in_the_expected_language() {
        assert_eq!(plan_rescue(&request(PORTUGUESE)), None);
    }

    #[test]
    fn skips_when_english_is_the_expected_language() {
        let request = RescueRequest {
            requested_language: Some("en"),
            ..request(ENGLISH_LEAK)
        };
        assert_eq!(plan_rescue(&request), None);
    }

    #[test]
    fn skips_when_translating_to_english() {
        let request = RescueRequest {
            translate_to_english: true,
            ..request(ENGLISH_LEAK)
        };
        assert_eq!(plan_rescue(&request), None);
    }

    #[test]
    fn skips_clips_too_short_for_the_second_engine() {
        let request = RescueRequest {
            audio_secs: 0.6,
            ..request("Yeah, exactly.")
        };
        assert_eq!(plan_rescue(&request), None);
    }

    #[test]
    fn audio_detection_of_the_expected_language_is_trusted() {
        assert_eq!(
            classify_detection("pt", Some("pt")),
            AutoDetection::Expected
        );
        assert_eq!(
            classify_detection("pt", Some("pt-BR")),
            AutoDetection::Expected
        );
    }

    #[test]
    fn audio_detection_of_english_keeps_the_original() {
        assert_eq!(
            classify_detection("pt", Some("en")),
            AutoDetection::SpokenEnglish
        );
    }

    #[test]
    fn any_other_audio_detection_asks_for_a_forced_run() {
        assert_eq!(classify_detection("pt", Some("ru")), AutoDetection::Unclear);
        assert_eq!(classify_detection("pt", None), AutoDetection::Unclear);
    }

    #[test]
    fn accepts_a_rescue_in_the_expected_language() {
        assert!(rescue_is_usable("pt", ENGLISH_LEAK, PORTUGUESE));
    }

    #[test]
    fn rejects_an_empty_or_still_english_rescue() {
        assert!(!rescue_is_usable("pt", ENGLISH_LEAK, "  "));
        assert!(!rescue_is_usable("pt", ENGLISH_LEAK, ENGLISH_LEAK));
    }

    /// Saídas reais do Whisper em cortes de ruído de uma reunião.
    #[test]
    fn rejects_a_rescue_much_shorter_than_the_original() {
        assert!(!rescue_is_usable(
            "pt",
            "We got some problems. Yeah, we'll we'll see what.",
            "bem"
        ));
        assert!(!rescue_is_usable("pt", "It's kind of five.", "Now"));
    }

    #[test]
    fn rejects_a_rescue_much_longer_than_the_original() {
        let invented = "O que é? Obrigado, pessoal. E nem eu vou passar por um lugar tão longe.";
        assert!(!rescue_is_usable("pt", "Yeah, because", invented));
    }

    #[test]
    fn rejects_a_rescue_in_another_alphabet() {
        assert!(!rescue_is_usable("pt", "Yeah, because", "É, de 커플"));
        assert!(rescue_is_usable("pt", "Yeah, because", "É, porque não"));
    }

    const TURBO_Q8: &str =
        "handy-computer/whisper-large-v3-turbo-gguf/whisper-large-v3-turbo-Q8_0.gguf";
    const TURBO_Q4: &str =
        "handy-computer/whisper-large-v3-turbo-gguf/whisper-large-v3-turbo-Q4_K_M.gguf";
    const PARAKEET: &str =
        "handy-computer/parakeet-tdt-0.6b-v3-gguf/parakeet-tdt-0.6b-v3-Q8_0.gguf";

    #[test]
    fn picks_any_downloaded_quantization_of_the_rescue_model() {
        let models = [
            (PARAKEET, true, false),
            (TURBO_Q8, false, false),
            (TURBO_Q4, true, false),
        ];
        assert_eq!(
            pick_rescue_model(models),
            RescueModel::Ready(TURBO_Q4.to_string())
        );
    }

    #[test]
    fn asks_for_a_download_when_the_rescue_model_is_missing() {
        let models = [(PARAKEET, true, false), (TURBO_Q8, false, false)];
        assert_eq!(
            pick_rescue_model(models),
            RescueModel::Missing(TURBO_Q8.to_string())
        );
    }

    #[test]
    fn waits_while_the_rescue_model_is_downloading() {
        let models = [(TURBO_Q8, false, true)];
        assert_eq!(pick_rescue_model(models), RescueModel::Unavailable);
    }

    #[test]
    fn is_unavailable_when_the_catalog_has_no_rescue_model() {
        assert_eq!(
            pick_rescue_model([(PARAKEET, true, false)]),
            RescueModel::Unavailable
        );
    }
}
