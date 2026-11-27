pub fn text_key(raw: &str) -> String {
    raw.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn money_to_cents(raw: &str) -> Option<i64> {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if !cleaned.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let (whole, fraction) = match classify_separators(&cleaned) {
        Separator::Decimal(index) => (&cleaned[..index], &cleaned[index + 1..]),
        Separator::Thousands => (cleaned.as_str(), ""),
        Separator::Invalid => return None,
    };
    let whole_digits: String = whole.chars().filter(char::is_ascii_digit).collect();
    let fraction_digits: String = fraction.chars().filter(char::is_ascii_digit).collect();
    if fraction_digits.len() > 2 {
        return None;
    }
    let units = if whole_digits.is_empty() {
        0
    } else {
        whole_digits.parse::<i64>().ok()?
    };
    let cents = match fraction_digits.len() {
        0 => 0,
        1 => fraction_digits.parse::<i64>().ok()? * 10,
        _ => fraction_digits.parse::<i64>().ok()?,
    };
    units.checked_mul(100)?.checked_add(cents)
}

enum Separator {
    Decimal(usize),
    Thousands,
    Invalid,
}

fn classify_separators(value: &str) -> Separator {
    let separators: Vec<(usize, u8)> = value
        .bytes()
        .enumerate()
        .filter(|(_, b)| *b == b'.' || *b == b',')
        .collect();
    let Some(&(last_index, last_separator)) = separators.last() else {
        return Separator::Thousands;
    };
    let digits_after = value.len() - last_index - 1;
    let mixed = separators.iter().any(|(_, b)| *b != last_separator);
    match (separators.len(), mixed) {
        (1, _) => match digits_after {
            1 | 2 => Separator::Decimal(last_index),
            3 => Separator::Thousands,
            _ => Separator::Invalid,
        },
        (_, true) => match digits_after {
            1 | 2 => Separator::Decimal(last_index),
            _ => Separator::Invalid,
        },
        (_, false) => {
            let groups: Vec<&str> = value.split(['.', ',']).collect();
            if groups[1..].iter().all(|group| group.len() == 3) {
                Separator::Thousands
            } else {
                Separator::Invalid
            }
        }
    }
}

pub fn date_to_iso(raw: &str) -> Option<String> {
    let text = raw.trim().to_lowercase();
    let (year, month, day) = parse_numeric_date(&text).or_else(|| parse_named_date(&text))?;
    valid_civil(year, month, day).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

pub fn is_iso_date(value: &str) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return false;
    }
    match (
        year.parse::<u32>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) {
        (Ok(y), Ok(m), Ok(d)) => valid_civil(y, m, d),
        _ => false,
    }
}

fn valid_civil(year: u32, month: u32, day: u32) -> bool {
    (1900..=2100).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
}

fn parse_numeric_date(text: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = text.split(['-', '/', '.']).collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let numbers = parts
        .iter()
        .map(|part| part.parse::<u32>().ok())
        .collect::<Option<Vec<u32>>>()?;
    match (parts[0].len(), parts[2].len()) {
        (4, _) => Some((numbers[0], numbers[1], numbers[2])),
        (_, 4) => Some((numbers[2], numbers[1], numbers[0])),
        _ => None,
    }
}

fn parse_named_date(text: &str) -> Option<(u32, u32, u32)> {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty() && *word != "de")
        .collect();
    let [day, month, year] = words.as_slice() else {
        return None;
    };
    if !month.chars().all(char::is_alphabetic) {
        return None;
    }
    let day: u32 = day.parse().ok()?;
    let year: u32 = year.parse().ok()?;
    Some((year, month_number(month)?, day))
}

fn month_number(name: &str) -> Option<u32> {
    let prefix: String = name.chars().take(3).collect();
    match prefix.as_str() {
        "ene" | "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "abr" | "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "ago" | "aug" => Some(8),
        "sep" | "set" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dic" | "dec" => Some(12),
        _ => None,
    }
}

pub fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_key_normalizes_case_and_punctuation() {
        assert_eq!(text_key("AMZN Mktp US*2K3"), "amzn mktp us 2k3");
        assert_eq!(text_key("  Blue   Cafe  "), "blue cafe");
    }

    #[test]
    fn money_accepts_european_and_us_formats() {
        assert_eq!(money_to_cents("1.234,50"), Some(123_450));
        assert_eq!(money_to_cents("1,234.50"), Some(123_450));
        assert_eq!(money_to_cents("12,30 €"), Some(1_230));
        assert_eq!(money_to_cents("$ 9.99"), Some(999));
        assert_eq!(money_to_cents("12.5"), Some(1_250));
    }

    #[test]
    fn money_treats_three_digit_groups_as_thousands() {
        assert_eq!(money_to_cents("1.234"), Some(123_400));
        assert_eq!(money_to_cents("12,345"), Some(1_234_500));
    }

    #[test]
    fn money_rejects_text_without_digits() {
        assert_eq!(money_to_cents(""), None);
        assert_eq!(money_to_cents("abc"), None);
    }

    #[test]
    fn money_rejects_ambiguous_separators() {
        assert_eq!(money_to_cents("1,234.567"), None);
        assert_eq!(money_to_cents("12.3456"), None);
        assert_eq!(money_to_cents("1.23.456"), None);
        assert_eq!(money_to_cents("12,"), None);
    }

    #[test]
    fn money_accepts_grouped_thousands_without_decimals() {
        assert_eq!(money_to_cents("1.234.567"), Some(123_456_700));
    }

    #[test]
    fn dates_normalize_to_iso() {
        assert_eq!(date_to_iso("12/11/2026").as_deref(), Some("2026-11-12"));
        assert_eq!(date_to_iso("11.12.2026").as_deref(), Some("2026-12-11"));
        assert_eq!(date_to_iso("2026-11-12").as_deref(), Some("2026-11-12"));
        assert_eq!(date_to_iso("12 nov 2026").as_deref(), Some("2026-11-12"));
        assert_eq!(
            date_to_iso("5 de marzo de 2026").as_deref(),
            Some("2026-03-05")
        );
    }

    #[test]
    fn dates_reject_impossible_values() {
        assert_eq!(date_to_iso("31/02/2026"), None);
        assert_eq!(date_to_iso("13/13/2026"), None);
        assert_eq!(date_to_iso("29/02/2025"), None);
        assert_eq!(date_to_iso("29/02/2024").as_deref(), Some("2024-02-29"));
    }

    #[test]
    fn iso_validation_checks_the_calendar() {
        assert!(is_iso_date("2026-11-12"));
        assert!(!is_iso_date("2026-02-30"));
        assert!(!is_iso_date("26-11-12"));
    }
}
