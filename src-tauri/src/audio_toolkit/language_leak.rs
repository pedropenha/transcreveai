//! Detecção de "vazamento de inglês": o texto saiu em inglês quando se
//! esperava outro idioma.
//!
//! O Parakeet v3 não aceita indicação de idioma e, em fala curta ou baixa,
//! escreve inglês por cima de áudio em português (medido: 24–30% dos cortes
//! de reunião). Este módulo só decide **se** isso aconteceu — a correção
//! (retranscrever o trecho com um modelo de idioma fixo) mora em
//! `managers::transcription::rescue`.
//!
//! A decisão é por frase e usa palavras gramaticais do inglês (artigos,
//! pronomes, auxiliares): texto no idioma esperado com termos em inglês
//! ("white label", "dashboard", "PowerPoint") quase não as contém, enquanto
//! inglês de verdade é feito delas. O detector estatístico
//! ([`detect_output_language`]) entra como segundo sinal para texto longo.

use super::lang_id::detect_output_language;

/// Mínimo de palavras gramaticais do inglês numa frase para considerá-la.
const MIN_ENGLISH_WORDS: usize = 2;
/// Densidade mínima (palavras gramaticais do inglês / palavras da frase),
/// como fração `NUM/DEN` para ficar em aritmética inteira.
const MIN_ENGLISH_DENSITY_NUM: usize = 2;
const MIN_ENGLISH_DENSITY_DEN: usize = 5;

/// Palavras gramaticais do inglês que **não** são palavras do português.
/// Homógrafos ficam de fora de propósito: `a`, `do`, `no`, `as`, `me`,
/// `come`, `for`, `some`, `time`, `use`.
const ENGLISH_FUNCTION_WORDS: &[&str] = &[
    "the",
    "and",
    "of",
    "to",
    "in",
    "on",
    "at",
    "an",
    "or",
    "if",
    "is",
    "are",
    "am",
    "was",
    "were",
    "be",
    "been",
    "it",
    "its",
    "this",
    "that",
    "these",
    "those",
    "there",
    "here",
    "i",
    "you",
    "he",
    "she",
    "we",
    "they",
    "him",
    "her",
    "them",
    "us",
    "my",
    "your",
    "our",
    "their",
    "what",
    "when",
    "where",
    "which",
    "who",
    "how",
    "why",
    "with",
    "from",
    "by",
    "up",
    "out",
    "about",
    "because",
    "but",
    "so",
    "not",
    "all",
    "just",
    "like",
    "can",
    "could",
    "will",
    "would",
    "should",
    "must",
    "have",
    "has",
    "had",
    "did",
    "does",
    "got",
    "get",
    "go",
    "going",
    "see",
    "say",
    "said",
    "know",
    "think",
    "mean",
    "then",
    "well",
    "yeah",
    "maybe",
    "exactly",
    "it's",
    "that's",
    "what's",
    "there's",
    "he's",
    "she's",
    "let's",
    "i'm",
    "i've",
    "i'll",
    "i'd",
    "you're",
    "you've",
    "you'll",
    "we're",
    "we've",
    "we'll",
    "they're",
    "they've",
    "they'll",
    "don't",
    "doesn't",
    "didn't",
    "isn't",
    "aren't",
    "wasn't",
    "can't",
    "won't",
    "couldn't",
    "wouldn't",
    "shouldn't",
    "haven't",
    "hasn't",
];

/// Palavras gramaticais do português: a presença delas numa frase conta contra
/// a hipótese de inglês (frase em português citando um título, por exemplo).
const PORTUGUESE_FUNCTION_WORDS: &[&str] = &[
    "a", "o", "as", "os", "um", "uma", "de", "do", "da", "dos", "das", "no", "na", "nos", "nas",
    "em", "e", "ou", "que", "não", "nao", "eu", "você", "voce", "ele", "ela", "é", "está", "tá",
    "tô", "tem", "tenho", "foi", "vai", "vou", "para", "pra", "com", "por", "mas", "se", "só",
    "isso", "esse", "essa", "meu", "minha", "aqui", "aí", "já", "né", "então", "muito", "como",
    "mais", "gente",
];

/// O idioma em que a transcrição deveria sair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedLanguage {
    /// Código base ISO 639-1 em minúsculas (`"pt"`, nunca `"pt-BR"`).
    pub code: String,
    /// `true` quando veio de uma escolha de idioma (configuração de ditado ou
    /// idioma da reunião); `false` quando foi deduzido do idioma da interface.
    pub explicit: bool,
}

/// Resolve o idioma esperado: a escolha explícita vence; em `auto`, vale o
/// idioma da interface. Inglês esperado devolve `None` — não há vazamento a
/// corrigir.
pub fn expected_language(requested: Option<&str>, app_language: &str) -> Option<ExpectedLanguage> {
    let requested = requested.map(base_code).filter(|code| is_concrete(code));
    let (code, explicit) = match requested {
        Some(code) => (code, true),
        None => (base_code(app_language), false),
    };
    (is_concrete(&code) && code != "en").then_some(ExpectedLanguage { code, explicit })
}

/// `true` quando `text` tem ao menos uma frase em inglês, sendo que o idioma
/// esperado é `expected` (código base). Fecha em `false` na dúvida: um falso
/// positivo custa uma segunda transcrição.
///
/// Só decide para idiomas com lista de palavras gramaticais própria (hoje,
/// português): várias palavras gramaticais do inglês existem em outros
/// idiomas ("in", "am", "was" no alemão; "on", "or" no francês), e sem a lista
/// do idioma esperado não há como separar os dois casos.
pub fn english_leaked(text: &str, expected: &str) -> bool {
    let Some(expected_words) = function_words_of(expected) else {
        return false;
    };
    if text.trim().is_empty() {
        return false;
    }
    if text
        .split(['.', '?', '!'])
        .any(|sentence| sentence_is_english(sentence, expected_words))
    {
        return true;
    }
    let candidates = [expected.to_string(), "en".to_string()];
    detect_output_language(text, &candidates).as_deref() == Some("en")
}

pub(crate) fn base_code(language: &str) -> String {
    language
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

fn is_concrete(code: &str) -> bool {
    !code.is_empty() && code != "auto"
}

fn sentence_is_english(sentence: &str, expected_words: &[&str]) -> bool {
    let words = words(sentence);
    let is_english = |word: &String| ENGLISH_FUNCTION_WORDS.contains(&word.as_str());

    // Frase que já abre com duas palavras gramaticais do inglês ("You can
    // decide só confirmar…"): o modelo começou em inglês e voltou no meio.
    if words.len() >= MIN_ENGLISH_WORDS && words.iter().take(2).all(is_english) {
        return true;
    }

    let english = words.iter().filter(|word| is_english(word)).count();
    let expected_hits = words
        .iter()
        .filter(|word| expected_words.contains(&word.as_str()))
        .count();

    english >= MIN_ENGLISH_WORDS
        && english * MIN_ENGLISH_DENSITY_DEN >= words.len() * MIN_ENGLISH_DENSITY_NUM
        && english > expected_hits
}

fn function_words_of(language: &str) -> Option<&'static [&'static str]> {
    match language {
        "pt" => Some(PORTUGUESE_FUNCTION_WORDS),
        _ => None,
    }
}

/// Palavras em minúsculas; o apóstrofo fica (contrações são o sinal mais forte
/// de inglês) e o tipográfico `’` é normalizado.
fn words(sentence: &str) -> Vec<String> {
    sentence
        .replace('’', "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|word| word.trim_matches('\'').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expected(code: &str, explicit: bool) -> Option<ExpectedLanguage> {
        Some(ExpectedLanguage {
            code: code.to_string(),
            explicit,
        })
    }

    #[test]
    fn explicit_language_wins_over_interface_language() {
        assert_eq!(expected_language(Some("pt-BR"), "en"), expected("pt", true));
        assert_eq!(expected_language(Some("es"), "pt-BR"), expected("es", true));
    }

    #[test]
    fn auto_falls_back_to_interface_language() {
        assert_eq!(expected_language(None, "pt-BR"), expected("pt", false));
        assert_eq!(
            expected_language(Some("auto"), "pt_BR"),
            expected("pt", false)
        );
        assert_eq!(expected_language(Some("  "), "es"), expected("es", false));
    }

    #[test]
    fn english_is_never_an_expected_language_to_rescue() {
        assert_eq!(expected_language(Some("en"), "pt-BR"), None);
        assert_eq!(expected_language(None, "en-US"), None);
        assert_eq!(expected_language(None, ""), None);
    }

    /// Saídas reais do Parakeet v3 em cortes de uma reunião em português.
    #[test]
    fn flags_english_output_from_portuguese_audio() {
        for text in [
            "They said that yeah this is your",
            "We got some problems. Yeah, we'll we'll see what.",
            "Yeah, exactly.",
            "Well then print the problem. And it's",
            "What's it?",
            "I love that.",
            "You must not read that phases.",
            "Yeah, this one.",
            "I haven't took a colour scratch because we've blinked them on it.",
            "Well then the looks crash.",
            "Oh, we'll go to some of the quartz.",
            "I mean that's it like the pull up.",
            "Huh, it's probably how she is going to come to people and",
            "Maybe this is um",
            "How do they say that about?",
            "Yeah, that's it.",
            "Well it's not.",
            "It's kind of five.",
            "I see him.",
            "I got cinquenta mil lives.",
            "I would mandate a project for you to bash it. Perfect.",
        ] {
            assert!(english_leaked(text, "pt"), "should flag: {text}");
        }
    }

    #[test]
    fn flags_a_sentence_that_starts_in_english_and_returns_to_portuguese() {
        assert!(english_leaked(
            "You can decide só olhar aqui se eu tenho. Exatamente.",
            "pt"
        ));
    }

    #[test]
    fn flags_one_english_sentence_inside_portuguese_text() {
        assert!(english_leaked(
            "Beleza, então dá pra seguir. I mean that's it like the pull up. Tá bom?",
            "pt"
        ));
    }

    /// Português com termos em inglês é o caso normal de quem trabalha com
    /// tecnologia — não pode disparar a segunda transcrição.
    #[test]
    fn keeps_portuguese_with_english_terms() {
        for text in [
            "Eu preciso explicar para o time de vendas o que é um produto white label.",
            "Esse sistema é um dashboard que a gente tem, onde a gente conecta ele com o Azure DevOps.",
            "Visualmente eu tô achando muito PowerPoint.",
            "No chat GPT, será que você já tem acesso?",
            "A conta que você tem para baixar o aplicativo desktop é uma conta sua, é isso?",
            "Mas eu tentei no Firefox e não deu certo. Então, assim, já é um ponto para o Slack, né?",
            "Posso ver o arquivo em si ou abro o HTML?",
            "But ten in mente que o cliente não conhece o assunto de perto.",
            "O nome do filme é The Lord of the Rings.",
            "Não, não.",
            "No, no.",
            "Beleza.",
            "",
        ] {
            assert!(!english_leaked(text, "pt"), "should keep: {text}");
        }
    }

    #[test]
    fn keeps_single_ambiguous_interjections() {
        for text in ["Yeah.", "Okay.", "Oh.", "Sold.", "So opinion."] {
            assert!(!english_leaked(text, "pt"), "should keep: {text}");
        }
    }

    #[test]
    fn never_flags_when_english_is_expected() {
        assert!(!english_leaked("They said that yeah this is your", "en"));
    }

    #[test]
    fn stays_out_of_languages_without_a_function_word_list() {
        assert!(!english_leaked("I think that we should go there.", "es"));
        assert!(!english_leaked("Das war am Ende in der Stadt.", "de"));
    }

    #[test]
    fn keeps_a_single_english_courtesy() {
        assert!(!english_leaked("Thank you.", "pt"));
    }

    #[test]
    fn typographic_apostrophe_counts_as_a_contraction() {
        assert!(english_leaked("Yeah, that’s it.", "pt"));
    }
}
