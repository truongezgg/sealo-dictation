//! A line of the dictionary, and the small regular expressions a line may hold: `/pattern/ = replacement`.
//! Used by the server, which replaces, and by the app, which refuses a pattern that makes no sense.
//!
//! Known: `. [abc] [^a-z] \d \w \s \b ^ $ ( ) (?: ) | * + ? {2,5}` and `*? +?`. Case does not matter.
//! In the replacement: `$1` to `$9`, `$0` for the whole match, `\n`, `\t`.
#![allow(dead_code)]

pub enum Line<'a> {
    Words(&'a str, &'a str),
    Pattern(&'a str, &'a str),
}

const SIGNS: [&str; 4] = ["\t", "=", "→", "->"];

/// The two sides of a line; the sign between them may be `=`, an arrow, or a tab from Excel.
pub fn split_line(line: &str) -> Option<Line<'_>> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('/') {
        let mut escaped = false;
        for (i, c) in rest.char_indices() {
            if c == '/' && !escaped && i > 0 {
                let after = rest[i + 1..].trim_start_matches(' ');
                if after.is_empty() || SIGNS.iter().any(|s| after.starts_with(s)) {
                    let right = SIGNS.iter().find_map(|s| after.strip_prefix(s)).unwrap_or("");
                    return Some(Line::Pattern(&rest[..i], right.trim()));
                }
            }
            escaped = c == '\\' && !escaped;
        }
    }
    SIGNS.iter().find_map(|s| line.split_once(s)).map(|(a, b)| Line::Words(a.trim(), b.trim()))
}

enum Node {
    Char(char),
    Any,
    Set(Vec<(char, char)>, bool),
    Start,
    End,
    Edge,
    Group(Box<Node>, Option<usize>),
    All(Vec<Node>),
    Either(Vec<Node>),
    Repeat(Box<Node>, usize, usize, bool),
}

pub struct Pattern {
    root: Node,
}

type Groups = [Option<(usize, usize)>; 10];

impl Pattern {
    /// None when the pattern is not well formed.
    pub fn new(text: &str) -> Option<Pattern> {
        let mut parser = Parser { text: text.chars().collect(), at: 0, groups: 0 };
        let root = parser.either()?;
        (parser.at == parser.text.len() && !text.is_empty()).then_some(Pattern { root })
    }

    /// Replaces every match. A pattern that needs too much work leaves the text as it is.
    pub fn replace(&self, text: &str, with: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut run = Run { text: &chars, work: 0, depth: 0 };
        let (mut out, mut at) = (String::new(), 0);
        while at <= chars.len() {
            let mut hit = None;
            run.step(&self.root, at, &mut Groups::default(), &mut |_, end, groups| {
                hit = Some((end, *groups));
                true
            });
            if run.spent() {
                return text.to_string();
            }
            match hit {
                Some((end, mut groups)) if end > at => {
                    groups[0] = Some((at, end));
                    fill(&mut out, with, &chars, &groups);
                    at = end;
                }
                _ => {
                    out.extend(chars.get(at));
                    at += 1;
                }
            }
        }
        out
    }
}

fn fill(out: &mut String, with: &str, text: &[char], groups: &Groups) {
    let mut rest = with.chars().peekable();
    while let Some(c) = rest.next() {
        match (c, rest.peek().copied()) {
            ('$', Some(d @ '0'..='9')) => {
                rest.next();
                if let Some((a, b)) = groups[d as usize - '0' as usize] {
                    out.extend(&text[a..b]);
                }
            }
            ('\\', Some(e)) => {
                rest.next();
                out.push(match e {
                    'n' => '\n',
                    't' => '\t',
                    other => other,
                });
            }
            _ => out.push(c),
        }
    }
}

struct Parser {
    text: Vec<char>,
    at: usize,
    groups: usize,
}

const WORD: [(char, char); 5] = [('a', 'z'), ('0', '9'), ('_', '_'), ('\u{c0}', '\u{24f}'), ('\u{1ea0}', '\u{1eff}')];

impl Parser {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        let yes = self.peek() == Some(c);
        self.at += yes as usize;
        yes
    }

    fn either(&mut self) -> Option<Node> {
        let mut ways = vec![self.all()?];
        while self.eat('|') {
            ways.push(self.all()?);
        }
        Some(if ways.len() == 1 { ways.remove(0) } else { Node::Either(ways) })
    }

    fn all(&mut self) -> Option<Node> {
        let mut parts = Vec::new();
        while self.peek().is_some_and(|c| c != '|' && c != ')') {
            let part = self.one()?;
            let (low, high) = match self.peek() {
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                Some('?') => (0, 1),
                Some('{') => self.counts()?,
                _ => {
                    parts.push(part);
                    continue;
                }
            };
            self.at += 1;
            let greedy = !self.eat('?');
            if matches!(self.peek(), Some('*' | '+' | '?' | '{')) || matches!(part, Node::Start | Node::End | Node::Edge) {
                return None;
            }
            parts.push(Node::Repeat(Box::new(part), low, high, greedy));
        }
        Some(Node::All(parts))
    }

    /// {2} {2,} {2,5}; stops on the closing brace.
    fn counts(&mut self) -> Option<(usize, usize)> {
        let close = self.at + self.text[self.at..].iter().position(|&c| c == '}')?;
        let inside: String = self.text[self.at + 1..close].iter().collect();
        self.at = close;
        let (low, high) = match inside.split_once(',') {
            None => (inside.parse().ok()?, inside.parse().ok()?),
            Some((a, "")) => (a.parse().ok()?, usize::MAX),
            Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
        };
        (low <= high && low <= 1000).then_some((low, high))
    }

    fn one(&mut self) -> Option<Node> {
        let c = self.peek()?;
        self.at += 1;
        Some(match c {
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '*' | '+' | '?' | '{' => return None,
            '(' => {
                let number = if self.eat('?') {
                    if !self.eat(':') {
                        return None;
                    }
                    None
                } else {
                    self.groups += 1;
                    Some(self.groups).filter(|&n| n < 10)
                };
                let inside = self.either()?;
                if !self.eat(')') {
                    return None;
                }
                Node::Group(Box::new(inside), number)
            }
            '[' => {
                let not = self.eat('^');
                let mut ranges = Vec::new();
                loop {
                    let from = self.peek()?;
                    self.at += 1;
                    match from {
                        ']' if !ranges.is_empty() => break,
                        '\\' => match self.escape()? {
                            Node::Char(c) => ranges.push((c, c)),
                            Node::Set(more, false) => ranges.extend(more),
                            _ => return None,
                        },
                        _ if self.peek() == Some('-') && self.text.get(self.at + 1).is_some_and(|&c| c != ']') => {
                            let to = self.text[self.at + 1];
                            self.at += 2;
                            if to < from {
                                return None;
                            }
                            ranges.push((from, to));
                        }
                        _ => ranges.push((from, from)),
                    }
                }
                Node::Set(ranges, not)
            }
            '\\' => self.escape()?,
            c => Node::Char(c),
        })
    }

    fn escape(&mut self) -> Option<Node> {
        let c = self.peek()?;
        self.at += 1;
        let space = vec![(' ', ' '), ('\t', '\r'), ('\u{a0}', '\u{a0}')];
        Some(match c {
            'd' | 'D' => Node::Set(vec![('0', '9')], c == 'D'),
            's' | 'S' => Node::Set(space, c == 'S'),
            'w' | 'W' => Node::Set(WORD.to_vec(), c == 'W'),
            'b' => Node::Edge,
            'n' => Node::Char('\n'),
            't' => Node::Char('\t'),
            c if c.is_alphanumeric() => return None,
            c => Node::Char(c),
        })
    }
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn upper(c: char) -> char {
    c.to_uppercase().next().unwrap_or(c)
}

/// One search. `work` and `depth` keep a badly written pattern from holding up the dictation.
struct Run<'t> {
    text: &'t [char],
    work: usize,
    depth: usize,
}

type Next<'n, 't> = &'n mut dyn FnMut(&mut Run<'t>, usize, &mut Groups) -> bool;

impl<'t> Run<'t> {
    const MOST_WORK: usize = 400_000;
    const DEEPEST: usize = 500; // far from the end of a 2 MB stack, also in a debug build

    fn spent(&self) -> bool {
        self.work > Self::MOST_WORK
    }

    /// Does a node that takes exactly one character take this one?
    fn takes(node: &Node, c: char) -> Option<bool> {
        Some(match node {
            Node::Char(want) => lower(*want) == lower(c),
            Node::Any => c != '\n',
            Node::Set(ranges, not) => ranges.iter().any(|&(a, b)| [c, lower(c), upper(c)].iter().any(|x| (a..=b).contains(x))) != *not,
            _ => return None,
        })
    }

    fn step(&mut self, node: &Node, at: usize, groups: &mut Groups, next: Next<'_, 't>) -> bool {
        self.work += 1;
        if self.spent() {
            return false;
        }
        if self.depth >= Self::DEEPEST {
            self.work = usize::MAX / 2;
            return false;
        }
        self.depth += 1;
        let found = self.node(node, at, groups, next);
        self.depth -= 1;
        found
    }

    fn node(&mut self, node: &Node, at: usize, groups: &mut Groups, next: Next<'_, 't>) -> bool {
        let word = |i: usize| self.text.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
        match node {
            Node::Start => at == 0 && next(self, at, groups),
            Node::End => at == self.text.len() && next(self, at, groups),
            Node::Edge => (at > 0 && word(at - 1)) != word(at) && next(self, at, groups),
            Node::Group(inside, number) => {
                let before = *groups;
                let found = self.step(inside, at, groups, &mut |run, end, groups| {
                    let old = number.map(|n| groups[n].replace((at, end)));
                    if next(run, end, groups) {
                        return true;
                    }
                    if let (Some(n), Some(old)) = (*number, old) {
                        groups[n] = old;
                    }
                    false
                });
                if !found {
                    *groups = before;
                }
                found
            }
            Node::All(parts) => self.all(parts, at, groups, next),
            Node::Either(ways) => ways.iter().any(|way| self.step(way, at, groups, next)),
            Node::Repeat(one, low, high, greedy) => {
                if Self::takes(one, ' ').is_none() {
                    return self.repeat(one, *low, *high, *greedy, at, groups, next);
                }
                // single characters need no recursion
                let run = self.text[at..].iter().take(*high).take_while(|&&c| Self::takes(one, c) == Some(true)).count();
                self.work += run;
                if run < *low {
                    return false;
                }
                let mut counts: Box<dyn Iterator<Item = usize>> = if *greedy { Box::new((*low..=run).rev()) } else { Box::new(*low..=run) };
                counts.any(|n| {
                    self.work += 1;
                    !self.spent() && next(self, at + n, groups)
                })
            }
            single => self.text.get(at).is_some_and(|&c| Self::takes(single, c) == Some(true)) && next(self, at + 1, groups),
        }
    }

    fn all(&mut self, parts: &[Node], at: usize, groups: &mut Groups, next: Next<'_, 't>) -> bool {
        match parts.split_first() {
            None => next(self, at, groups),
            Some((first, rest)) => self.step(first, at, groups, &mut |run, end, groups| run.all(rest, end, groups, next)),
        }
    }

    fn repeat(&mut self, one: &Node, low: usize, high: usize, greedy: bool, at: usize, groups: &mut Groups, next: Next<'_, 't>) -> bool {
        if low == 0 && !greedy && next(self, at, groups) {
            return true;
        }
        let more = high > 0
            && self.step(one, at, groups, &mut |run, end, groups| {
                // an empty round would go on for ever
                (end > at || low > 0) && run.repeat(one, low.saturating_sub(1), high.saturating_sub(1), greedy, end, groups, next)
            });
        more || low == 0 && greedy && next(self, at, groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(pattern: &str, with: &str, text: &str) -> String {
        Pattern::new(pattern).unwrap_or_else(|| panic!("{pattern}")).replace(text, with)
    }

    #[test]
    fn replaces() {
        assert_eq!(r(r"ba\s?(xeo|seo|sẹo)", "Paseo", "Mở Ba seo, rồi baxeo và BA SẸO."), "Mở Paseo, rồi Paseo và Paseo.");
        assert_eq!(r(r"phiên bản (\d+) chấm (\d+)", "v$1.$2", "bản này là Phiên bản 12 chấm 3 nhé"), "bản này là v12.3 nhé");
        assert_eq!(r(r"\s*xuống dòng\s*", r"\n", "một xuống dòng hai"), "một\nhai");
        assert_eq!(r(r"\bờ+\b,?\s*", "", "Ờ, thì ờờ tôi bờ sông"), "thì tôi bờ sông");
        assert_eq!(r(r"^a|c$", "x", "abcabc"), "xbcabx");
        assert_eq!(r(r"(a)(b)?", "[$1$2$0]", "ab a"), "[abab] [aa]");
        assert_eq!(r(r"[^a-c\s]+", "-", "abc xyz đ c"), "abc - - c");
        assert_eq!(r(r"<.+?>", "", "<a>b<cc>"), "b");
        assert_eq!(r(r"(?:ha){2,3}", "!", "ha haha hahahaha"), "ha ! !ha");
        assert_eq!(r(r"x*", "y", "axxb"), "ayb");
        assert_eq!(r(r"(\w+) (\w+)", "$2 $1", "xin chào các bạn"), "chào xin bạn các");
        assert_eq!(r(r"1\+1=2\$?", "$$", "1+1=2$"), "$$");
    }

    #[test]
    fn refuses_nonsense() {
        for bad in ["", "(", ")", "a)", "[a", "*a", "a**", "a{3,1}", r"\q", "(?=a)", "[z-a]", "a|*", "^*"] {
            assert!(Pattern::new(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn gives_up_in_time() {
        let text = "a".repeat(3000);
        let start = std::time::Instant::now();
        assert_eq!(r("(a+)+b", "x", &text), text);
        assert_eq!(r("(a|aa)*c", "x", &text), text);
        assert_eq!(r("(.*)(.*)(.*)(.*)z", "x", &text), text);
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn splits_lines() {
        let words = |line| match split_line(line) {
            Some(Line::Words(a, b)) => format!("w {a}|{b}"),
            Some(Line::Pattern(a, b)) => format!("p {a}|{b}"),
            None => "none".into(),
        };
        assert_eq!(words("gu gồ = Google"), "w gu gồ|Google");
        assert_eq!(words(r"/a\/b=c/ = x=y"), r"p a\/b=c|x=y");
        assert_eq!(words("/ờ+/ ="), "p ờ+|");
        assert_eq!(words("/ờ+/\tà"), "p ờ+|à");
        assert_eq!(words("/ and = và"), "w / and|và");
        assert_eq!(words("nothing"), "none");
    }
}
