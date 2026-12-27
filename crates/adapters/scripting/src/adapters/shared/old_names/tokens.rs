//! Just enough of the Lua and Rhai lexers to tell names and punctuation from comments and
//! strings.
use std::iter::Peekable;
use std::str::CharIndices;

/// The language a source is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::adapters) enum Syntax {
    Lua,
    Rhai,
}

/// One piece of code, as far as finding a name needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Token<'code> {
    Word(&'code str),
    /// The `.` between a value and its field, and Lua's `:` of a method call.
    Dot,
    /// A lone `=`.
    Assign,
    /// Rhai's `:` between a key and its value.
    Colon,
    Other,
}

impl<'code> Token<'code> {
    /// The name, when the token is one.
    pub(super) const fn word(self) -> Option<&'code str> {
        match self {
            Self::Word(word) => Some(word),
            _ => None,
        }
    }
}

/// The code of `source`, in order, without its comments and strings.
pub(super) fn tokens(source: &str, syntax: Syntax) -> Vec<Token<'_>> {
    let mut lexer = Lexer {
        source,
        chars: source.char_indices().peekable(),
        syntax,
        found: Vec::new(),
        braces: Vec::new(),
    };
    while let Some((offset, character)) = lexer.chars.next() {
        lexer.take(offset, character);
    }
    lexer.found
}

/// What a `{` that is still open belongs to.
#[derive(Debug, Clone, Copy)]
enum Brace {
    Code,
    /// The `${` of a Rhai string, whose `}` goes back into the string.
    Interpolation,
}

struct Lexer<'code> {
    source: &'code str,
    chars: Peekable<CharIndices<'code>>,
    syntax: Syntax,
    found: Vec<Token<'code>>,
    braces: Vec<Brace>,
}

impl Lexer<'_> {
    /// Takes the token or the skipped text that begins with `character` at `at`.
    fn take(&mut self, offset: usize, character: char) {
        match character {
            '"' | '\'' => self.skip_string(character),
            '`' if self.syntax == Syntax::Rhai => self.skip_backtick(),
            '{' => self.open_brace(),
            '}' => self.close_brace(),
            _ if character.is_whitespace() => {}
            _ if is_name(character) => self.take_word(offset),
            _ => self.take_punctuation(offset, character),
        }
    }

    fn take_punctuation(&mut self, offset: usize, character: char) {
        match (character, self.syntax) {
            ('-', Syntax::Lua) if self.next_is('-') => self.skip_lua_comment(),
            ('/', Syntax::Rhai) if self.next_is('/') => self.skip_line(),
            ('/', Syntax::Rhai) if self.next_is('*') => self.skip_block_comment(),
            ('[', Syntax::Lua) if self.skip_long_bracket(offset) => {}
            _ => {
                let token = self.symbol(character);
                self.found.push(token);
            }
        }
    }

    /// The token of the symbol `character`, eating the rest of a two-character one.
    fn symbol(&mut self, character: char) -> Token<'static> {
        match (character, self.syntax) {
            ('.', _) if self.next_is('.') => Token::Other,
            ('.', _) | (':', Syntax::Lua) => Token::Dot,
            (':', Syntax::Rhai) => Token::Colon,
            ('=' | '~' | '<' | '>' | '!', _) if self.next_is('=') => Token::Other,
            ('=', _) => Token::Assign,
            _ => Token::Other,
        }
    }

    /// Eats the next character when it is `wanted`.
    fn next_is(&mut self, wanted: char) -> bool {
        self.chars.next_if(|(_, next)| *next == wanted).is_some()
    }

    fn take_word(&mut self, start: usize) {
        while self.chars.next_if(|(_, next)| is_name(*next)).is_some() {}
        let end = self
            .chars
            .peek()
            .map_or(self.source.len(), |(offset, _)| *offset);
        let word = self.source.get(start..end).unwrap_or_default();
        self.found.push(Token::Word(word));
    }

    fn skip_string(&mut self, quote: char) {
        self.found.push(Token::Other);
        while let Some((_, next)) = self.chars.next_if(|(_, next)| *next != quote) {
            self.skip_escaped(next);
        }
        self.chars.next();
    }

    /// Skips the character an escaping `\` covers, when `character` is one.
    fn skip_escaped(&mut self, character: char) {
        if character == '\\' {
            self.chars.next();
        }
    }

    /// Skips a Rhai back-tick string up to its end or to the code of a `${`.
    fn skip_backtick(&mut self) {
        self.found.push(Token::Other);
        while self.backtick_goes_on() {}
    }

    /// Takes one character of a back-tick string: whether the string goes on after it.
    fn backtick_goes_on(&mut self) -> bool {
        let Some((_, next)) = self.chars.next() else {
            return false;
        };
        next != '`' && !self.opens_interpolation(next)
    }

    /// Whether `character` starts a `${`, which is then noted as open.
    fn opens_interpolation(&mut self, character: char) -> bool {
        let opens = character == '$' && self.next_is('{');
        if opens {
            self.braces.push(Brace::Interpolation);
        }
        opens
    }

    fn open_brace(&mut self) {
        self.braces.push(Brace::Code);
        self.found.push(Token::Other);
    }

    fn close_brace(&mut self) {
        if matches!(self.braces.pop(), Some(Brace::Interpolation)) {
            self.skip_backtick();
        } else {
            self.found.push(Token::Other);
        }
    }

    fn skip_line(&mut self) {
        while self.chars.next_if(|(_, next)| *next != '\n').is_some() {}
    }

    fn skip_lua_comment(&mut self) {
        let long = match self.chars.next_if(|(_, next)| *next == '[') {
            Some((offset, _)) => self.skip_long_bracket(offset),
            None => false,
        };
        if !long {
            self.skip_line();
        }
    }

    /// Skips the Lua long bracket whose first `[` is at `at`, if one starts there.
    fn skip_long_bracket(&mut self, offset: usize) -> bool {
        let rest = self.source.get(offset..).unwrap_or_default();
        let level = rest.chars().skip(1).take_while(|next| *next == '=').count();
        let opening = level.saturating_add(2);
        if rest.chars().nth(opening.saturating_sub(1)) != Some('[') {
            return false;
        }
        let closing = format!("]{}]", "=".repeat(level));
        let body = rest.get(opening..).unwrap_or_default();
        let length = body.find(&closing).map_or(rest.len(), |found| {
            found.saturating_add(opening).saturating_add(closing.len())
        });
        self.skip_to(offset.saturating_add(length));
        self.found.push(Token::Other);
        true
    }

    /// Skips every character before the byte `end`.
    fn skip_to(&mut self, end: usize) {
        while self.chars.next_if(|(offset, _)| *offset < end).is_some() {}
    }

    /// Skips a Rhai block comment, which nests.
    fn skip_block_comment(&mut self) {
        let mut depth: usize = 1;
        while depth > 0
            && let Some((_, next)) = self.chars.next()
        {
            depth = self.depth_after(depth, next);
        }
    }

    /// How deep in block comments the lexer is once it has read `next`.
    fn depth_after(&mut self, depth: usize, next: char) -> usize {
        match next {
            '*' if self.next_is('/') => depth.saturating_sub(1),
            '/' if self.next_is('*') => depth.saturating_add(1),
            _ => depth,
        }
    }
}

/// Whether `character` belongs to a name.
const fn is_name(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}
