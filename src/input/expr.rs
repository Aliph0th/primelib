use rug::ops::Pow;
use rug::Integer;
use std::fmt;

/// Upper bound on the size of a power result, in bits.
const MAX_POW_BITS: u64 = 1 << 33;

#[derive(Debug)]
pub struct ExprError {
    pub pos: usize,
    pub msg: String,
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "position {}: {}", self.pos + 1, self.msg)
    }
}

impl std::error::Error for ExprError {}

type R = Result<Integer, ExprError>;

/// Grammar:
///   expr  = term (('+' | '-') term)*
///   term  = power ('*' power)*
///   power = unary (('^' | '**') power)?
///   unary = '-' unary | '(' expr ')' | number
///   number = decimal | 0x… | 0b…, underscores allowed
pub fn parse_expression(src: &str) -> R {
    let mut p = Parser {
        s: src.as_bytes(),
        pos: 0,
    };
    let v = p.expr()?;
    p.skip_ws();
    if p.pos != p.s.len() {
        return Err(p.err("unexpected trailing characters"));
    }
    Ok(v)
}

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn err(&self, msg: &str) -> ExprError {
        ExprError {
            pos: self.pos,
            msg: msg.into(),
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.s.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<u8> {
        self.s.get(self.pos + 1).copied()
    }

    fn expr(&mut self) -> R {
        let mut v = self.term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    v += self.term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    v -= self.term()?;
                }
                _ => return Ok(v),
            }
        }
    }

    fn term(&mut self) -> R {
        let mut v = self.power()?;
        while self.peek() == Some(b'*') && self.peek2() != Some(b'*') {
            self.pos += 1;
            v *= self.power()?;
        }
        Ok(v)
    }

    fn power(&mut self) -> R {
        let base = self.unary()?;
        let op_len = match (self.peek(), self.peek2()) {
            (Some(b'^'), _) => 1,
            (Some(b'*'), Some(b'*')) => 2,
            _ => return Ok(base),
        };
        self.pos += op_len;
        let at = self.pos;
        let exp = self.power()?;
        let e = exp.to_u32().ok_or(ExprError {
            pos: at,
            msg: "exponent outside 0..2^32".into(),
        })?;
        if base.significant_bits() as u64 * e as u64 > MAX_POW_BITS {
            return Err(ExprError {
                pos: at,
                msg: "the result would be too large".into(),
            });
        }
        Ok(base.pow(e))
    }

    fn unary(&mut self) -> R {
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.unary()?)
            }
            Some(b'(') => {
                self.pos += 1;
                let v = self.expr()?;
                if self.peek() != Some(b')') {
                    return Err(self.err("expected ')'"));
                }
                self.pos += 1;
                Ok(v)
            }
            Some(c) if c.is_ascii_digit() => self.number(),
            Some(_) => Err(self.err("expected a number")),
            None => Err(self.err("unexpected end of expression")),
        }
    }

    fn number(&mut self) -> R {
        let start = self.pos;
        let radix = match (self.s[self.pos], self.peek2()) {
            (b'0', Some(b'x' | b'X')) => 16,
            (b'0', Some(b'b' | b'B')) => 2,
            _ => 10,
        };
        if radix != 10 {
            self.pos += 2;
        }
        let digits_start = self.pos;
        while self.pos < self.s.len()
            && (self.s[self.pos].is_ascii_alphanumeric() || self.s[self.pos] == b'_')
        {
            self.pos += 1;
        }
        let digits: String = std::str::from_utf8(&self.s[digits_start..self.pos])
            .expect("ASCII")
            .chars()
            .filter(|&c| c != '_')
            .collect();
        Integer::from_str_radix(&digits, radix).map_err(|_| ExprError {
            pos: start,
            msg: "invalid number".into(),
        })
    }
}
