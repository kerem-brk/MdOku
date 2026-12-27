//! Kod renklendirme: küçük, tablo tabanlı. Tam bir dil çözümleyici değil, okumayı kolaylaştırır.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Keyword,
    Text,
    Comment,
    Number,
}

struct Lang {
    names: &'static str,
    words: &'static str,
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    /// Satır sonunda biten metin tırnakları
    quotes: &'static str,
    /// Birden çok satıra yayılabilen metinler
    long: &'static [(&'static str, &'static str)],
    flags: u8,
}

const NOCASE: u8 = 1;
/// `ad: değer` / `ad = değer` satırlarında ad renklenir
const KEYS: u8 = 2;
const MARKUP: u8 = 4;
/// Rust: `'a` ömür adıdır, `'a'` harftir
const TICK: u8 = 8;

const C: &[(&str, &str)] = &[("/*", "*/")];
const NONE: Lang = Lang { names: "", words: "", line: &[], block: &[], quotes: "", long: &[], flags: 0 };

static LANGS: &[Lang] = &[
    NONE,
    Lang { names: "rust rs", words: "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type union unsafe use where while", line: &["//"], block: C, long: &[("\"", "\"")], flags: TICK, ..NONE },
    Lang { names: "c h cpp c++ cc cxx hpp ino arduino", words: "alignas auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false float for friend goto if inline int long namespace new noexcept nullptr operator override private protected public return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while", line: &["//"], block: C, quotes: "\"'", ..NONE },
    Lang { names: "csharp cs c#", words: "abstract as async await base bool break byte case catch char class const continue decimal default delegate do double else enum event false finally fixed float for foreach get if in init int interface internal is long namespace new null object operator out override params private protected public readonly record ref return sealed set short static string struct switch this throw true try typeof uint ulong using var virtual void when where while yield", line: &["//"], block: C, quotes: "\"'", ..NONE },
    Lang { names: "java kotlin kt kts scala swift dart", words: "abstract actor any as async await boolean break byte case catch char class const continue data default defer do double else enum extends extension false final finally float for fun func guard if implements import in init instanceof int interface internal is lateinit let long new nil null object open override package private protected protocol public return sealed self short static struct super suspend switch synchronized this throw throws true try val var void volatile when while", line: &["//"], block: C, quotes: "\"'", long: &[("\"\"\"", "\"\"\"")], ..NONE },
    Lang { names: "javascript js jsx mjs cjs typescript ts tsx node", words: "abstract any as async await boolean break case catch class const continue debugger declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface keyof let namespace never new null number of private protected public readonly return set static string super switch this throw true try type typeof undefined unknown var void while yield", line: &["//"], block: C, quotes: "\"'", long: &[("`", "`")], ..NONE },
    Lang { names: "python py python3 py3", words: "False None True and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return self try while with yield", line: &["#"], quotes: "\"'", long: &[("\"\"\"", "\"\"\""), ("'''", "'''")], ..NONE },
    Lang { names: "go golang", words: "any bool break byte case chan const continue default defer else error fallthrough false float64 for func go goto if import int int64 interface iota map nil package range return rune select string struct switch true type uint var", line: &["//"], block: C, quotes: "\"'", long: &[("`", "`")], ..NONE },
    Lang { names: "php", words: "abstract array as break case catch class const continue declare default do echo else elseif empty extends false final finally fn for foreach function global if implements include instanceof interface isset match namespace new null private protected public readonly require require_once return static switch this throw trait true try unset use var void while yield", line: &["//", "#"], block: C, quotes: "", long: &[("\"", "\""), ("'", "'")], flags: NOCASE },
    Lang { names: "sql mysql postgresql postgres pgsql plsql tsql sqlite", words: "add all alter and as asc begin between bigint boolean by case char check column commit constraint create cross database date decimal default delete desc distinct drop else end exists false foreign from full function group having if in index inner insert int integer into is join key left like limit not null numeric offset on or order outer primary procedure references return right rollback select set table text then timestamp trigger true truncate union unique update values varchar view when where with", line: &["--"], block: C, long: &[("'", "'")], quotes: "\"", flags: NOCASE },
    Lang { names: "json jsonc json5", words: "true false null", line: &["//"], block: C, quotes: "\"", flags: KEYS, ..NONE },
    Lang { names: "yaml yml toml ini properties conf env dockerfile", words: "true false null yes no on off True False", line: &["#", ";"], quotes: "\"'", flags: KEYS, ..NONE },
    Lang { names: "html xml svg xhtml vue svelte xaml", block: &[("<!--", "-->")], flags: MARKUP, ..NONE },
    Lang { names: "css scss sass less", words: "important media import keyframes supports from to auto none inherit initial unset", block: C, line: &[], quotes: "\"'", flags: KEYS, ..NONE },
    Lang { names: "bash sh shell zsh console fish", words: "alias break case continue declare do done echo elif else esac eval exec exit export false fi for function if in local read readonly return set shift source sudo then trap true unset until while", line: &["#"], long: &[("\"", "\""), ("'", "'")], ..NONE },
    Lang { names: "powershell ps1 pwsh ps", words: "begin break catch class continue data do dynamicparam else elseif end enum exit filter finally for foreach function hidden if in param process return static switch throw trap try until using while", line: &["#"], block: &[("<#", "#>")], long: &[("\"", "\""), ("'", "'")], flags: NOCASE, ..NONE },
];

/// Kod bloğunun başındaki addan dil numarası; 0: tanınmıyor.
pub fn find(info: &str) -> u8 {
    let name = info.split([' ', ',', '{', '\t']).next().unwrap_or("").to_ascii_lowercase();
    if name.is_empty() {
        return 0;
    }
    LANGS.iter().position(|l| l.names.split(' ').any(|n| n == name)).unwrap_or(0) as u8
}

fn at(t: &[u16], i: usize, s: &str) -> bool {
    t.len() >= i + s.len() && s.bytes().zip(&t[i..]).all(|(a, &b)| a as u16 == b)
}

fn seek(t: &[u16], from: usize, end: &str, escape: bool) -> Option<usize> {
    let mut i = from;
    while i < t.len() {
        if escape && t[i] == b'\\' as u16 {
            i += 2;
        } else if at(t, i, end) {
            return Some(i + end.len());
        } else {
            i += 1;
        }
    }
    None
}

fn is_word(u: u16) -> bool {
    u == b'_' as u16 || char::from_u32(u as u32).is_some_and(char::is_alphanumeric)
}

fn is_space(u: u16) -> bool {
    matches!(u, 32 | 9 | 10 | 13)
}

/// Parçayı tarar ve bir sonraki parçanın başlangıç durumunu döndürür.
/// Durum: 0 düz, 1.. açık kalmış yorum ya da metin. `out` yoksa yalnızca durum izlenir (hızlı yol).
pub fn scan(lang: u8, t: &[u16], state: u8, mut out: Option<&mut dyn FnMut(usize, usize, Class)>) -> u8 {
    let Some(l) = LANGS.get(lang as usize).filter(|_| lang > 0) else { return 0 };
    let want = out.is_some();
    let mut emit = |a: usize, b: usize, c: Class| {
        if let (Some(f), true) = (out.as_mut(), b > a) {
            f(a, b.min(t.len()) - a, c)
        }
    };
    if l.flags & MARKUP != 0 {
        return markup(t, state, &mut emit);
    }
    let nb = l.block.len();
    let open = |s: usize| if s < nb { (l.block[s].1, Class::Comment) } else { (l.long[s - nb].1, Class::Text) };
    let mut i = 0;
    if state > 0 && (state as usize) <= nb + l.long.len() {
        let (end, class) = open(state as usize - 1);
        match seek(t, 0, end, class == Class::Text) {
            Some(e) => {
                emit(0, e, class);
                i = e;
            }
            None => {
                emit(0, t.len(), class);
                return state;
            }
        }
    }
    'scan: while i < t.len() {
        let u = t[i];
        let prev = if i == 0 { 10 } else { t[i - 1] };
        for m in l.line {
            // `#` ve `;` yalnızca boşluktan sonra yorumdur (renk#kodu, a;b).
            if at(t, i, m) && (m.len() > 1 || is_space(prev)) {
                let e = t[i..].iter().position(|&c| c == 10).map_or(t.len(), |n| i + n);
                emit(i, e, Class::Comment);
                i = e;
                continue 'scan;
            }
        }
        for s in 0..nb + l.long.len() {
            let start = if s < nb { l.block[s].0 } else { l.long[s - nb].0 };
            if at(t, i, start) {
                let (end, class) = open(s);
                let e = seek(t, i + start.len(), end, class == Class::Text);
                emit(i, e.unwrap_or(t.len()), class);
                match e {
                    Some(e) => i = e,
                    None => return s as u8 + 1,
                }
                continue 'scan;
            }
        }
        let keys = l.flags & KEYS != 0;
        if u < 128 && l.quotes.as_bytes().contains(&(u as u8)) && !(keys && is_word(prev)) {
            let mut e = i + 1;
            while e < t.len() && t[e] != u && t[e] != 10 {
                e += if t[e] == b'\\' as u16 { 2 } else { 1 };
            }
            let e = (e + 1).min(t.len());
            let key = keys && t[e..].iter().find(|c| !matches!(c, 32 | 9)) == Some(&(b':' as u16));
            emit(i, e, if key { Class::Keyword } else { Class::Text });
            i = e;
            continue;
        }
        if l.flags & TICK != 0 && u == b'\'' as u16 {
            let e = if t.get(i + 1) == Some(&(b'\\' as u16)) { seek(t, i + 3, "'", false).filter(|e| *e < i + 14) } else { (t.get(i + 2) == Some(&u)).then_some(i + 3) };
            if let Some(e) = e {
                emit(i, e, Class::Text);
                i = e;
            } else {
                i += 1;
            }
            continue;
        }
        if !is_word(u) {
            i += 1;
            continue;
        }
        let digit = (48..58).contains(&u);
        let mut e = i + 1;
        while e < t.len() && (is_word(t[e]) || (digit && t[e] == b'.' as u16 && t.get(e + 1).is_some_and(|c| (48..58).contains(c)))) {
            e += 1;
        }
        if keys && !digit {
            while e < t.len() && (is_word(t[e]) || matches!(t[e], 45 | 46)) {
                e += 1;
            }
        }
        if want {
            if digit {
                emit(i, e, Class::Number);
            } else if (keys && is_key(t, i, e)) || is_keyword(l, &t[i..e], prev) {
                emit(i, e, Class::Keyword);
            }
        }
        i = e;
    }
    0
}

/// Satır başındaki `ad:` ya da `ad =`; `- ad:` da sayılır.
fn is_key(t: &[u16], a: usize, b: usize) -> bool {
    let next = t[b..].iter().find(|c| !matches!(c, 32 | 9));
    let first = t[..a].iter().rev().take_while(|c| **c != 10).all(|c| matches!(c, 32 | 9 | 45));
    first && matches!(next, Some(&(58 | 61)))
}

fn is_keyword(l: &Lang, w: &[u16], prev: u16) -> bool {
    if w.len() > 12 || matches!(prev, 36 | 46) {
        return false; // $if ve nesne.type anahtar kelime değildir
    }
    let nocase = l.flags & NOCASE != 0;
    l.words.split(' ').any(|k| {
        k.len() == w.len() && k.bytes().zip(w).all(|(a, &b)| b < 128 && if nocase { a.eq_ignore_ascii_case(&(b as u8)) } else { a == b as u8 })
    })
}

/// Durum: 0 metin, 1 yorum, 2 etiket içi, 3 `"` içinde, 4 `'` içinde
fn markup(t: &[u16], mut state: u8, emit: &mut dyn FnMut(usize, usize, Class)) -> u8 {
    let mut i = 0;
    while i < t.len() {
        match state {
            1 | 3 | 4 => {
                let (end, class, next) = match state {
                    1 => ("-->", Class::Comment, 0),
                    3 => ("\"", Class::Text, 2),
                    _ => ("'", Class::Text, 2),
                };
                let e = seek(t, i, end, false);
                emit(i, e.unwrap_or(t.len()), class);
                match e {
                    Some(e) => i = e,
                    None => return state,
                }
                state = next;
            }
            2 => {
                match t[i] {
                    34 => {
                        emit(i, i + 1, Class::Text);
                        state = 3
                    }
                    39 => {
                        emit(i, i + 1, Class::Text);
                        state = 4
                    }
                    62 => {
                        emit(i, i + 1, Class::Keyword);
                        state = 0
                    }
                    _ => {}
                }
                i += 1;
            }
            _ if at(t, i, "<!--") => state = 1,
            _ if t[i] == 60 && t.get(i + 1).is_some_and(|&c| is_word(c) || matches!(c, 33 | 47 | 63)) => {
                let mut e = i + 2;
                while e < t.len() && (is_word(t[e]) || matches!(t[e], 45 | 58)) {
                    e += 1;
                }
                emit(i, e, Class::Keyword);
                i = e;
                state = 2;
            }
            _ => i += 1,
        }
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use Class::*;

    fn run(lang: &str, src: &str) -> Vec<(String, Class)> {
        let t: Vec<u16> = src.encode_utf16().collect();
        let mut v = vec![];
        scan(find(lang), &t, 0, Some(&mut |a, n, c| v.push((String::from_utf16_lossy(&t[a..a + n]), c))));
        v
    }
    fn is(lang: &str, src: &str, want: &[(&str, Class)]) {
        let got = run(lang, src);
        assert_eq!(got.iter().map(|(s, c)| (s.as_str(), *c)).collect::<Vec<_>>(), want, "{lang}: {src}");
    }

    #[test]
    fn diller() {
        is("rust,ignore", "let x: &'a str = \"ş\\\"\"; // n 1\n'c'", &[("let", Keyword), ("\"ş\\\"\"", Text), ("// n 1", Comment), ("'c'", Text)]);
        is("py", "def f(): # y\n  '''a\nb''' 1.5", &[("def", Keyword), ("# y", Comment), ("'''a\nb'''", Text), ("1.5", Number)]);
        is("json", "{\"a\": \"b\", \"c\": true}", &[("\"a\"", Keyword), ("\"b\"", Text), ("\"c\"", Keyword), ("true", Keyword)]);
        is("yaml", "- ad: don't # not\nurl: a#b", &[("ad", Keyword), ("# not", Comment), ("url", Keyword)]);
        is("SQL", "Select 1 -- a", &[("Select", Keyword), ("1", Number), ("-- a", Comment)]);
        is("html", "<a href=\"x\">if</a>", &[("<a", Keyword), ("\"", Text), ("x\"", Text), (">", Keyword), ("</a", Keyword), (">", Keyword)]);
        is("bash", "echo $if \"a b\"", &[("echo", Keyword), ("\"a b\"", Text)]);
        assert!(run("bilinmeyen", "if 1").is_empty() && run("", "if").is_empty());
    }

    #[test]
    fn durum_parcalar_arasi_tasinir() {
        let u = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        for (lang, a, b, class) in [("c", "int a; /* uzun", "hâlâ yorum */ int", Comment), ("js", "x = `a", "b` + if", Text), ("html", "<!-- a", "b --> <p>", Comment)] {
            let l = find(lang);
            let st = scan(l, &u(a), 0, None);
            assert!(st > 0);
            let mut first = None;
            assert_eq!(scan(l, &u(b), st, Some(&mut |s, _, c| first = first.or(Some((s, c))))), if lang == "html" { 0 } else { 0 });
            assert_eq!(first, Some((0, class)));
        }
    }

    #[test]
    fn bozuk_girdiler() {
        let bits = ["\"", "'", "\\", "/*", "*/", "`", "#", "<", "<!--", ">", "\n", "a", "1.", "ş", "-", ":", "'\\"];
        for l in 0..LANGS.len() as u8 {
            for a in bits {
                for b in bits {
                    for c in bits {
                        let t: Vec<u16> = format!("{a}{b}{c}").encode_utf16().collect();
                        for st in 0..6 {
                            let mut end = 0;
                            let s1 = scan(l, &t, st, Some(&mut |s, n, _| { assert!(s >= end && s + n <= t.len()); end = s + n; }));
                            assert_eq!(s1, scan(l, &t, st, None));
                        }
                    }
                }
            }
        }
    }
}
