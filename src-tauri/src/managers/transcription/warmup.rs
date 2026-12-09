//! Aquecimento do motor transcribe-cpp na GPU.
//!
//! A primeira inferência depois de carregar um modelo na GPU paga um custo
//! único de preparação do backend (medido numa RTX 3050 com Parakeet v3:
//! 6,7 s para 28 s de áudio, contra 0,5–0,7 s nas transcrições seguintes).
//! Rodar um trecho curto e descartável ainda dentro do carregamento tira esse
//! custo do primeiro ditado: quem dita enquanto o modelo carrega já espera
//! pelo carregamento, e o tempo gasto aqui seria gasto na primeira
//! transcrição de qualquer forma.

use super::panic_payload_message;
use anyhow::{anyhow, Result};
use log::{info, warn};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;
use transcribe_cpp::{RunOptions, Session};

const WARMUP_SAMPLE_RATE_HZ: usize = 16_000;
const WARMUP_DURATION_SECS: usize = 2;
/// Um tom baixo em vez de silêncio: garante que o caminho inteiro (encoder e
/// decoder) seja exercitado mesmo que o motor trate zeros de forma especial.
const WARMUP_TONE_HZ: f32 = 220.0;
const WARMUP_AMPLITUDE: f32 = 0.05;

/// Áudio sintético do aquecimento (mono, 16 kHz). Nunca sai do processo.
pub(super) fn warmup_clip() -> Vec<f32> {
    let step = std::f32::consts::TAU * WARMUP_TONE_HZ / WARMUP_SAMPLE_RATE_HZ as f32;
    (0..WARMUP_SAMPLE_RATE_HZ * WARMUP_DURATION_SECS)
        .map(|index| WARMUP_AMPLITUDE * (step * index as f32).sin())
        .collect()
}

/// Roda uma inferência descartável na sessão recém-criada.
///
/// Um erro do motor só é registrado — o modelo continua utilizável e a
/// primeira transcrição apenas volta a ser a lenta. Um pânico devolve `Err`:
/// a sessão pode ter ficado inconsistente e o carregamento deve falhar em vez
/// de entregá-la.
pub(super) fn warm_up(session: &mut Session, model_id: &str) -> Result<()> {
    let clip = warmup_clip();
    let started = Instant::now();
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        session.run(&clip, &RunOptions::default())
    }));
    match outcome {
        Ok(Ok(_)) => info!(
            "Warmed up model '{}' on the GPU in {}ms",
            model_id,
            started.elapsed().as_millis()
        ),
        Ok(Err(error)) => warn!(
            "GPU warm-up of model '{}' failed (first transcription will be slower): {}",
            model_id, error
        ),
        Err(payload) => {
            return Err(anyhow!(
                "Model {} panicked during the GPU warm-up: {}",
                model_id,
                panic_payload_message(payload.as_ref())
            ))
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmup_clip_lasts_the_configured_duration() {
        let clip = warmup_clip();

        assert_eq!(clip.len(), WARMUP_SAMPLE_RATE_HZ * WARMUP_DURATION_SECS);
    }

    #[test]
    fn warmup_clip_is_audible_but_never_clips() {
        let clip = warmup_clip();

        let peak = clip.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        let energy = clip.iter().map(|s| s * s).sum::<f32>() / clip.len() as f32;

        assert!(peak <= WARMUP_AMPLITUDE);
        assert!(energy.sqrt() > WARMUP_AMPLITUDE / 2.0);
    }

    #[test]
    fn warmup_clip_holds_only_finite_samples() {
        assert!(warmup_clip().iter().all(|sample| sample.is_finite()));
    }
}
