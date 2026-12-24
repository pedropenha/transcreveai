//! Espaço depois da pontuação (FR-014-10): "certo.Então" → "certo. Então".
//!
//! Só age quando os dois lados são palavras, para não mexer em números
//! ("3.500", "10:30"), endereços, nomes de arquivo, siglas e termos do
//! dicionário. Emendas sem pontuação ("baixarPerfeito") ficam de fora de
//! propósito (FR-014-11): separá-las quebraria "WhatsApp" e "iPhone".

/// Palavras de uma letra que podem abrir frase ("certo.A gente vai"). Qualquer
/// outra letra sozinha depois do ponto é abreviação ("Ph.D").
const ONE_LETTER_WORDS: &[char] = &['A', 'À', 'E', 'É', 'I', 'O', 'Ó'];

/// Primeiro caractere dos blocos CJK: essas escritas não separam frases com
/// espaço.
const FIRST_CJK_CHAR: u32 = 0x2E80;

/// Garante o espaço em cada trecho sem espaços do texto. `protected_terms` são
/// as entradas do dicionário, que mantêm a pontuação interna ("Node.Js").
pub(super) fn run(text: &str, protected_terms: &[String]) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|token| {
            if is_address(token) {
                token.to_string()
            } else {
                separate(token, protected_terms)
            }
        })
        .collect()
}

/// Extensões que marcam um nome de arquivo ("Relatorio.Final.docx").
const FILE_EXTENSIONS: &[&str] = &[
    "csv", "doc", "docx", "html", "jpeg", "jpg", "js", "json", "md", "mp3", "mp4", "pdf", "png",
    "ppt", "pptx", "py", "rs", "ts", "tsx", "txt", "wav", "xls", "xlsx", "xml", "zip",
];

/// URL, e-mail, caminho ou nome de arquivo: a pontuação faz parte dele.
fn is_address(token: &str) -> bool {
    let token = token.to_lowercase();
    token.contains(['/', '\\', '@']) || token.starts_with("www.") || is_file_name(&token)
}

fn is_file_name(lowercase_token: &str) -> bool {
    lowercase_token
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .rsplit_once('.')
        .is_some_and(|(_, extension)| FILE_EXTENSIONS.contains(&extension))
}

fn is_separator(c: char) -> bool {
    matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '…')
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() && (c as u32) < FIRST_CJK_CHAR
}

fn separate(token: &str, protected_terms: &[String]) -> String {
    let chars: Vec<char> = token.chars().collect();
    let mut out = String::with_capacity(token.len() + 1);
    let mut i = 0;
    while i < chars.len() {
        if !is_separator(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let end = chars[i..]
            .iter()
            .position(|c| !is_separator(*c))
            .map_or(chars.len(), |offset| i + offset);
        out.extend(&chars[i..end]);
        if needs_space(&chars, i, end) && !inside_term(&chars, i, protected_terms) {
            out.push(' ');
        }
        i = end;
    }
    out
}

/// Se a pontuação `chars[start..end]` separa duas palavras grudadas.
fn needs_space(chars: &[char], start: usize, end: usize) -> bool {
    let (before, after) = (&chars[..start], &chars[end..]);
    let between_words = before.last().is_some_and(|c| is_word_char(*c))
        && after.first().is_some_and(|c| is_word_char(*c));
    if !between_words {
        return false;
    }
    match &chars[start..end] {
        ['.'] => dot_ends_sentence(before, after),
        // "std::string"
        [':', rest @ ..] if !rest.is_empty() && rest.iter().all(|c| *c == ':') => false,
        _ => true,
    }
}

/// O ponto sozinho é ambíguo: também aparece em siglas, domínios e arquivos.
/// Encerra frase quando vem depois de uma palavra e antes de outra iniciada em
/// maiúscula — e não toda em maiúsculas ("ASP.NET", "relatorio.PDF").
fn dot_ends_sentence(before: &[char], after: &[char]) -> bool {
    let word_before = before
        .iter()
        .rev()
        .take_while(|c| c.is_alphanumeric())
        .count();
    let word_after: Vec<char> = after
        .iter()
        .copied()
        .take_while(|c| c.is_alphanumeric())
        .collect();
    let starts_sentence = match word_after.as_slice() {
        [only] => ONE_LETTER_WORDS.contains(only),
        [first, rest @ ..] => first.is_uppercase() && rest.iter().any(|c| c.is_lowercase()),
        [] => false,
    };
    word_before >= 2 && starts_sentence
}

/// Se a posição `at` está dentro de um termo do dicionário.
fn inside_term(chars: &[char], at: usize, terms: &[String]) -> bool {
    terms.iter().any(|term| {
        let term: Vec<char> = term.chars().map(fold).collect();
        let len = term.len();
        len > 0
            && (at.saturating_sub(len - 1)..=at)
                .filter(|start| start + len <= chars.len())
                .any(|start| {
                    chars[start..start + len]
                        .iter()
                        .map(|c| fold(*c))
                        .eq(term.iter().copied())
                })
    })
}

/// Minúscula de um caractere só, para os índices continuarem alinhados.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(text: &str) -> String {
        run(text, &[])
    }

    /// AC-014-06.
    #[test]
    fn separates_words_glued_by_punctuation() {
        for (input, expected) in [
            ("certo.Então vamos", "certo. Então vamos"),
            ("oi,tudo bem", "oi, tudo bem"),
            ("sério?Não acredito", "sério? Não acredito"),
            ("oi!tudo bem", "oi! tudo bem"),
            ("lista:pão;leite", "lista: pão; leite"),
            ("bem...então", "bem... então"),
            ("bem…então", "bem… então"),
            ("o quê?!Não", "o quê?! Não"),
            ("certo.A gente vai", "certo. A gente vai"),
            ("certo.É isso", "certo. É isso"),
            ("no transcreve.ai,depois", "no transcreve.ai, depois"),
        ] {
            assert_eq!(fixed(input), expected);
        }
    }

    /// AC-014-06.
    #[test]
    fn keeps_numbers_addresses_acronyms_and_names() {
        for text in [
            "3.500",
            "10:30",
            "1,5",
            "transcreve.ai",
            "WhatsApp",
            "iPhone",
            "S.A.",
            "a Petrobras S.A.Então",
            "relatorio.pdf",
            "relatorio.PDF",
            "Relatorio.Final.docx",
            "(Planilha.Vendas.xlsx),",
            "ASP.NET",
            "Ph.D",
            "https://exemplo.com/a?b=c",
            "www.Exemplo.Com",
            "nome.Sobrenome@exemplo.com",
            "C:\\Pasta.Nova\\a",
            "std::string",
            "baixarPerfeito",
            "你好,世界",
        ] {
            assert_eq!(fixed(text), text);
        }
    }

    #[test]
    fn already_spaced_text_and_line_breaks_are_untouched() {
        for text in ["Oi, tudo bem? Sim.", "Um.\nDois.\n\nTrês.", "", "  "] {
            assert_eq!(fixed(text), text);
        }
    }

    #[test]
    fn dictionary_terms_keep_their_punctuation() {
        let terms = vec!["Node.Js".to_string(), "Yahoo!Mail".to_string()];
        assert_eq!(run("uso node.Js hoje", &terms), "uso node.Js hoje");
        assert_eq!(run("abre o Yahoo!Mail", &terms), "abre o Yahoo!Mail");
        assert_eq!(run("certo.Então", &terms), "certo. Então");
    }
}
