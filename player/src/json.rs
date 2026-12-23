//! A strict JSON reader that decodes straight into typed values and says where a bad one starts.
//!
//! `record!` and `names!` declare a struct or enum together with its decoder: unknown and repeated
//! keys are refused, a key without a default is required, and only objects make structs.
use std::borrow::Cow;
use std::collections::BTreeMap;

/// `data` sits five deep and may itself nest 64 levels, its scalars included.
const MAX_DEPTH: u32 = 68;

/// Why decoding stopped: what was wanted at byte `at`, and the innermost key being read.
#[derive(Debug)]
pub struct Bad(Box<Misfit>);

#[derive(Debug)]
struct Misfit {
    at: usize,
    expected: &'static str,
    field: Option<Cow<'static, str>>,
}

pub type Result<T> = std::result::Result<T, Bad>;

/// A value that can be read from JSON.
pub trait Json: Sized {
    fn read(r: &mut Reader) -> Result<Self>;
}

pub struct Reader<'a> {
    src: &'a [u8],
    at: usize,
    depth: u32,
}

/// Decodes a whole document.
pub fn decode<T: Json>(src: &[u8]) -> Result<T> {
    let mut r = Reader { src, at: 0, depth: 0 };
    let value = T::read(&mut r)?;
    if r.next().is_some() {
        return Err(r.bad("the end of the file"));
    }
    Ok(value)
}

impl Bad {
    #[cold]
    pub fn new(at: usize, expected: &'static str) -> Bad {
        Bad(Box::new(Misfit { at, expected, field: None }))
    }

    /// Names the key being read, unless one further in is already named.
    #[cold]
    pub fn within(mut self, field: impl Into<Cow<'static, str>>) -> Bad {
        self.0.field.get_or_insert_with(|| field.into());
        self
    }

    /// `Line 1, column 9: expected a number in "time"`, counting columns in bytes.
    #[cold]
    pub fn describe(&self, src: &[u8]) -> String {
        let Misfit { at, expected, field } = &*self.0;
        let before = &src[..*at];
        let line = before.iter().filter(|b| **b == b'\n').count() + 1;
        let column = before.iter().rev().take_while(|b| **b != b'\n').count() + 1;
        let place = field.as_ref().map(|name| format!(" in \"{name}\"")).unwrap_or_default();
        format!("Line {line}, column {column}: expected {expected}{place}")
    }
}

impl<'a> Reader<'a> {
    /// Skips white space and returns the byte after it, without taking it.
    pub fn next(&mut self) -> Option<u8> {
        while let Some(b' ' | b'\n' | b'\t' | b'\r') = self.src.get(self.at) {
            self.at += 1;
        }
        self.src.get(self.at).copied()
    }

    pub fn at(&self) -> usize {
        self.at
    }

    fn bad(&self, expected: &'static str) -> Bad {
        Bad::new(self.at, expected)
    }

    /// Takes `want`, the next byte that isn't white space.
    pub fn expect(&mut self, want: u8, expected: &'static str) -> Result<()> {
        if self.next() != Some(want) {
            return Err(self.bad(expected));
        }
        self.at += 1;
        Ok(())
    }

    /// Enters a list or an object and returns where it starts.
    pub fn open(&mut self, bracket: u8, expected: &'static str) -> Result<usize> {
        self.expect(bracket, expected)?;
        let start = self.at - 1;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Bad::new(start, "at most 68 levels of nesting"));
        }
        Ok(start)
    }

    /// Moves to the next item, past the comma unless it is the `first`; `false` past `close`.
    fn item(&mut self, first: &mut bool, close: u8, expected: &'static str) -> Result<bool> {
        let first = std::mem::replace(first, false);
        match self.next() {
            Some(b) if b == close => {
                self.at += 1;
                self.depth -= 1;
                Ok(false)
            }
            Some(b',') if !first => {
                self.at += 1;
                match self.next() {
                    Some(b) if b == close => Err(self.bad("a value after the comma")),
                    _ => Ok(true),
                }
            }
            _ if first => Ok(true),
            _ => Err(self.bad(expected)),
        }
    }

    /// The next key of an object and where it starts, or `None` past its end.
    pub fn key(&mut self, first: &mut bool) -> Result<Option<(Cow<'a, str>, usize)>> {
        if !self.item(first, b'}', "`,` or `}`")? {
            return Ok(None);
        }
        self.next();
        let at = self.at;
        let key = self.text()?;
        self.expect(b':', "`:`")?;
        Ok(Some((key, at)))
    }

    /// Reads the value of the key `name`, found at byte `at`, into an empty `slot`.
    pub fn field<T: Json>(&mut self, slot: &mut Option<T>, name: &'static str, at: usize) -> Result<()> {
        if slot.is_some() {
            return Err(Bad::new(at, "each key once").within(name));
        }
        *slot = Some(T::read(self).map_err(|bad| bad.within(name))?);
        Ok(())
    }

    pub fn refuse(&mut self, key: Cow<str>, at: usize) -> Result<()> {
        Err(Bad::new(at, "a known key").within(key.into_owned()))
    }

    pub fn ignore(&mut self, _key: Cow<str>, _at: usize) -> Result<()> {
        self.skip()
    }

    fn literal(&mut self, word: &str) -> bool {
        self.next();
        let found = self.src[self.at..].starts_with(word.as_bytes());
        if found {
            self.at += word.len();
        }
        found
    }

    /// Takes a string, borrowed from the source unless it has escapes.
    pub fn text(&mut self) -> Result<Cow<'a, str>> {
        self.next();
        let start = self.at;
        self.expect(b'"', "a string")?;
        let mut unescaped = String::new();
        loop {
            let rest = &self.src[self.at..];
            let Some(plain) = rest.iter().position(|b| matches!(b, b'"' | b'\\' | ..b' ')) else {
                return Err(Bad::new(start, "a string that ends"));
            };
            let run = str::from_utf8(&rest[..plain]).map_err(|_| Bad::new(start, "UTF-8 text"))?;
            self.at += plain + 1;
            match rest[plain] {
                b'"' if unescaped.is_empty() => return Ok(Cow::Borrowed(run)),
                b'"' => return Ok(Cow::Owned(unescaped + run)),
                b'\\' => {
                    unescaped.push_str(run);
                    unescaped.push(self.escape().ok_or_else(|| Bad::new(start, "a string with valid escapes"))?);
                }
                _ => return Err(Bad::new(start, "a string without control characters")),
            }
        }
    }

    /// The character an escape stands for, its backslash already taken.
    fn escape(&mut self) -> Option<char> {
        let kind = *self.src.get(self.at)?;
        self.at += 1;
        Some(match kind {
            b'"' | b'\\' | b'/' => char::from(kind),
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let unit = self.hex4()?;
                if !(0xd800..0xdc00).contains(&unit) {
                    return char::from_u32(unit);
                }
                self.src[self.at..].starts_with(b"\\u").then(|| self.at += 2)?;
                let low = self.hex4()?.checked_sub(0xdc00).filter(|low| *low < 0x400)?;
                char::from_u32(0x10000 + ((unit - 0xd800) << 10) + low)?
            }
            _ => return None,
        })
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = self.src.get(self.at..self.at + 4)?;
        self.at += 4;
        digits.iter().try_fold(0, |n, d| Some(n * 16 + char::from(*d).to_digit(16)?))
    }

    fn digits(&mut self) -> bool {
        let start = self.at;
        while self.src.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        self.at > start
    }

    /// Takes the text of a number.
    fn number(&mut self, expected: &'static str) -> Result<&'a str> {
        self.next();
        let start = self.at;
        let take = |r: &mut Self, set: &[u8]| {
            let found = r.src.get(r.at).is_some_and(|b| set.contains(b));
            r.at += usize::from(found);
            found
        };
        take(self, b"-");
        let whole = take(self, b"0") || self.digits();
        let fraction = !take(self, b".") || self.digits();
        let exponent = !take(self, b"eE") || {
            take(self, b"+-");
            self.digits()
        };
        let text = str::from_utf8(&self.src[start..self.at]).expect("a number is ASCII");
        if whole && fraction && exponent { Ok(text) } else { Err(Bad::new(start, expected)) }
    }

    /// Checks and drops one value of any type.
    fn skip(&mut self) -> Result<()> {
        let mut first = true;
        match self.next() {
            Some(b'{') => {
                self.open(b'{', "an object")?;
                while self.key(&mut first)?.is_some() {
                    self.skip()?;
                }
            }
            Some(b'[') => {
                self.open(b'[', "a list")?;
                while self.item(&mut first, b']', "`,` or `]`")? {
                    self.skip()?;
                }
            }
            Some(b'"') => drop(self.text()?),
            Some(b't' | b'f') => drop(bool::read(self)?),
            Some(b'n') if self.literal("null") => {}
            _ => drop(self.number("a value")?),
        }
        Ok(())
    }
}

/// Any value at all, checked and dropped.
pub struct Skipped;

impl Json for Skipped {
    fn read(r: &mut Reader) -> Result<Self> {
        r.skip().map(|()| Skipped)
    }
}

/// A key that may be left out but, unlike an `Option`, not set to `null`.
pub struct Given<T>(pub Option<T>);

impl<T: Json> Json for Given<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        T::read(r).map(|value| Given(Some(value)))
    }
}

/// A key of free-form data: a value of any other type is not an error yet, only not a `T`.
pub struct Loose<T>(pub std::result::Result<T, Option<Bad>>);

impl<T: Json> Json for Loose<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        let start = (r.at, r.depth);
        match T::read(r) {
            Ok(value) => Ok(Loose(Ok(value))),
            Err(bad) => {
                (r.at, r.depth) = start;
                r.skip()?;
                Ok(Loose(Err(Some(bad))))
            }
        }
    }
}

impl<T> Loose<T> {
    pub fn ok(&self) -> Option<&T> {
        self.0.as_ref().ok()
    }
}

impl Json for f64 {
    fn read(r: &mut Reader) -> Result<Self> {
        let text = r.number("a number")?;
        match text.parse() {
            Ok(n) if f64::is_finite(n) => Ok(n),
            _ => Err(Bad::new(r.at - text.len(), "a number within range")),
        }
    }
}

impl Json for u64 {
    fn read(r: &mut Reader) -> Result<Self> {
        let text = r.number("a whole number")?;
        text.parse().map_err(|_| Bad::new(r.at - text.len(), "a whole number"))
    }
}

impl Json for bool {
    fn read(r: &mut Reader) -> Result<Self> {
        if r.literal("true") {
            Ok(true)
        } else if r.literal("false") {
            Ok(false)
        } else {
            Err(r.bad("true or false"))
        }
    }
}

impl Json for String {
    fn read(r: &mut Reader) -> Result<Self> {
        r.text().map(Cow::into_owned)
    }
}

impl<T: Json> Json for Option<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        if r.literal("null") { Ok(None) } else { T::read(r).map(Some) }
    }
}

impl<T: Json> Json for Vec<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        let (mut items, mut first) = (Vec::new(), true);
        r.open(b'[', "a list")?;
        while r.item(&mut first, b']', "`,` or `]`")? {
            items.push(T::read(r)?);
        }
        Ok(items)
    }
}

/// An object's members in file order. A repeated key keeps its first place and its last value.
pub struct Members<T>(pub Vec<(String, T)>);

impl<T: Json> Json for Members<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        let (mut members, mut places, mut first) = (Vec::new(), BTreeMap::new(), true);
        r.open(b'{', "an object")?;
        while let Some((id, _)) = r.key(&mut first)? {
            let value = T::read(r)?;
            let place = *places.entry(id.clone()).or_insert(members.len());
            if place < members.len() {
                members[place] = (id.into_owned(), value);
            } else {
                members.push((id.into_owned(), value));
            }
        }
        Ok(Members(members))
    }
}

/// Declares a struct read from an object. `field: Type = value` gives a missing key its default;
/// a field without one is required, and a struct
/// with none required gets a `Default`. Keys it doesn't have are `refuse`d or `ignore`d.
macro_rules! record {
    ($(#[$meta:meta])* $vis:vis struct $name:ident: $unknown:ident {
        $($(#[$note:meta])* $access:vis $field:ident: $type:ty = $default:expr,)*
    }) => {
        impl Default for $name {
            fn default() -> Self {
                $name { $($field: $default,)* }
            }
        }

        record!(@decode $(#[$meta])* $vis struct $name: $unknown {
            $($(#[$note])* $access $field: $type = $default,)*
        });
    };
    (@missing $start:ident, $field:ident) => {
        return Err($crate::json::Bad::new($start, "a value").within(stringify!($field)))
    };
    (@missing $start:ident, $field:ident, $default:expr) => { $default };
    ($(@decode)? $(#[$meta:meta])* $vis:vis struct $name:ident: $unknown:ident {
        $($(#[$note:meta])* $access:vis $field:ident: $type:ty $(= $default:expr)?,)*
    }) => {
        $(#[$meta])*
        $vis struct $name { $($(#[$note])* $access $field: $type,)* }

        impl $crate::json::Json for $name {
            fn read(r: &mut $crate::json::Reader) -> $crate::json::Result<Self> {
                $(let mut $field: Option<$type> = None;)*
                let mut first = true;
                let _start = r.open(b'{', "an object")?;
                while let Some((key, at)) = r.key(&mut first)? {
                    match &*key {
                        $(stringify!($field) => r.field(&mut $field, stringify!($field), at)?,)*
                        _ => r.$unknown(key, at)?,
                    }
                }
                Ok($name { $($field: match $field {
                    Some(value) => value,
                    None => record!(@missing _start, $field $(, $default)?),
                },)* })
            }
        }
    };
}

/// Declares an enum read from a string.
macro_rules! names {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($variant:ident = $text:literal,)* }) => {
        $(#[$meta])*
        $vis enum $name { $($variant,)* }

        impl $name {
            pub fn name(self) -> &'static str {
                match self { $($name::$variant => $text,)* }
            }
        }

        impl $crate::json::Json for $name {
            fn read(r: &mut $crate::json::Reader) -> $crate::json::Result<Self> {
                r.next();
                let start = r.at();
                match &*r.text()? {
                    $($text => Ok($name::$variant),)*
                    _ => Err($crate::json::Bad::new(start, concat!("one of", $(" ", $text),*))),
                }
            }
        }
    };
}

pub(crate) use {names, record};
