//! The number field controllers (`NumberFieldController` and its four classes), and Java's number
//! formatting (`String.format`, `NumberFormat.getInstance()`) in English.

use std::rc::Rc;

use mod_api::Text;

use super::{StringControllerElement, StringSource, Widget};
use crate::api::{Controller, Opt};
use crate::gfx::{Cx, Dim};

/// `T extends Number`.
pub trait Number: Copy + PartialEq + 'static {
    fn to_f64(self) -> f64;
    /// The Java narrowing cast.
    fn from_f64(value: f64) -> Self;
    /// The `DEFAULT_FORMATTER` of the type's controllers.
    fn default_format(self) -> Text;
    const MIN: Self;
    const MAX: Self;
}

macro_rules! number {
    ($t:ty, $decimals:literal) => {
        impl Number for $t {
            fn to_f64(self) -> f64 {
                self as f64
            }
            fn from_f64(value: f64) -> Self {
                value as $t
            }
            fn default_format(self) -> Text {
                Text::literal(java_format(self as f64, $decimals, true))
            }
            const MIN: Self = <$t>::MIN;
            const MAX: Self = <$t>::MAX;
        }
    };
}
number!(i32, 0);
number!(i64, 0);
number!(f32, 1);
number!(f64, 2);

fn group(digits: &str) -> String {
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Rounds the shortest decimal form of `v` to `decimals` places: digits before the point, digits
/// after it. `half_even` for `NumberFormat`, half up for `String.format`.
fn round_decimal(v: f64, decimals: usize, half_even: bool) -> (String, String) {
    let text = format!("{}", v.abs());
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    if frac.len() <= decimals {
        return (int.into(), format!("{frac:0<decimals$}"));
    }
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes().take(decimals)).map(|b| b - b'0').collect();
    let rest = &frac[decimals..];
    let half = rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0');
    let odd = digits.last().is_some_and(|d| d % 2 == 1);
    let up = if half && half_even { odd } else { rest.as_bytes()[0] >= b'5' };
    if up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let all: String = digits.iter().map(|d| (d + b'0') as char).collect();
    let (int, frac) = all.split_at(all.len() - decimals);
    (int.into(), frac.into())
}

/// `String.format("%.<decimals>f", v)`, with `%,` grouping if asked.
pub fn java_format(v: f64, decimals: usize, grouping: bool) -> String {
    if !v.is_finite() {
        return if v.is_nan() { "NaN" } else if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let (int, frac) = round_decimal(v, decimals, false);
    let int = if grouping { group(&int) } else { int };
    let sign = if v.is_sign_negative() && !(v == 0.0 && decimals == 0) { "-" } else { "" };
    if decimals == 0 { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
}

/// `NumberFormat.getInstance().format(v)`: grouped, at most three decimals.
pub fn number_format(v: f64) -> String {
    let (int, frac) = round_decimal(v, 3, true);
    let frac = frac.trim_end_matches('0');
    let sign = if v.is_sign_negative() { "-" } else { "" };
    if frac.is_empty() { format!("{sign}{}", group(&int)) } else { format!("{sign}{}.{frac}", group(&int)) }
}

/// `NumberFormat.parse`: the value of the longest number `s` starts with, and its length.
fn parse_prefix(s: &str) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let mut i = usize::from(b.first() == Some(&b'-'));
    let start = i;
    let mut point = false;
    while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && !point)) {
        point |= b[i] == b'.';
        i += 1;
    }
    if !b[start..i].iter().any(u8::is_ascii_digit) {
        return None;
    }
    // An exponent counts only with digits after the `E`.
    if i < b.len() && b[i] == b'E' {
        let digits = i + 1 + usize::from(b.get(i + 1) == Some(&b'-'));
        let mut j = digits;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > digits {
            i = j;
        }
    }
    s[..i].parse().ok().map(|v| (v, i))
}

/// `transformInput`.
fn transform_input(input: &str) -> String {
    match input {
        "" => "0".into(),
        "-" => "-0".into(),
        _ => input.replace(',', ""),
    }
}

pub struct NumberFieldController<N> {
    min: N,
    max: N,
    formatter: Rc<dyn Fn(N) -> Text>,
    whole: bool,
}

pub type IntegerFieldController = NumberFieldController<i32>;
pub type LongFieldController = NumberFieldController<i64>;
pub type FloatFieldController = NumberFieldController<f32>;
pub type DoubleFieldController = NumberFieldController<f64>;

impl<N: Number> NumberFieldController<N> {
    pub fn create() -> Self {
        NumberFieldController { min: N::MIN, max: N::MAX, formatter: Rc::new(N::default_format), whole: false }
    }
    pub fn range(mut self, min: N, max: N) -> Self {
        self.min = min;
        self.max = max;
        self
    }
    pub fn format_value(mut self, f: impl Fn(N) -> Text + 'static) -> Self {
        self.formatter = Rc::new(f);
        self
    }
    /// Takes only `-?\d+`, `-` or nothing, as Better Clouds' `CustomIntegerFieldController` does.
    pub fn whole_input(mut self) -> Self {
        self.whole = true;
        self
    }
}

impl<N: Number> Controller<N> for NumberFieldController<N> {
    fn format(&self, option: &dyn Opt<N>) -> Text {
        (self.formatter)(option.pending_value())
    }
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<N>>, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        let source = NumberSource { option: option.clone(), control: self };
        Box::new(StringControllerElement::new(cx, option, Box::new(source), dim, false))
    }
}

struct NumberSource<N> {
    option: Rc<dyn Opt<N>>,
    control: Rc<NumberFieldController<N>>,
}

impl<N: Number> StringSource for NumberSource<N> {
    fn get_string(&self) -> String {
        number_format(self.option.pending_value().to_f64())
    }
    fn set_from_string(&self, value: &str) {
        if let Some((v, _)) = parse_prefix(&transform_input(value)) {
            self.option.request_set(N::from_f64(v.clamp(self.control.min.to_f64(), self.control.max.to_f64())));
        }
    }
    fn is_input_valid(&self, input: &str) -> bool {
        if self.control.whole {
            let digits = input.strip_prefix('-').unwrap_or(input);
            return digits.bytes().all(|b| b.is_ascii_digit());
        }
        let input = transform_input(input);
        parse_prefix(&input).is_some_and(|(_, n)| n == input.len())
    }
    fn format_value(&self) -> Text {
        self.control.format(&*self.option)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_as_java() {
        assert_eq!(java_format(0.125, 2, false), "0.13");
        assert_eq!(java_format(5.25f32 as f64, 1, true), "5.3");
        assert_eq!(java_format(1234567.0, 0, true), "1,234,567");
        assert_eq!(java_format(-0.5, 2, false), "-0.50");
        assert_eq!(java_format(9.999, 2, false), "10.00");
        assert_eq!(number_format(10837.0), "10,837");
        assert_eq!(number_format(2.0), "2");
        assert_eq!(number_format(1.0625), "1.062");
    }

    #[test]
    fn parses_as_java() {
        assert_eq!(parse_prefix(&transform_input("-")), Some((-0.0, 2)));
        assert_eq!(parse_prefix("12.5x"), Some((12.5, 4)));
        assert_eq!(parse_prefix("x"), None);
        assert_eq!(parse_prefix(&transform_input("10,837")), Some((10837.0, 5)));
    }
}
