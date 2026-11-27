use rsi_core::Truth;

use crate::rng::Rng;

const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const SUFFIX_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const ITEMS: [&str; 10] = [
    "Coffee",
    "Whole wheat bread",
    "Olive oil",
    "Milk",
    "USB cable",
    "Book",
    "Gasoline 95",
    "Magazine",
    "Sandwich",
    "Ink cartridge",
];
const CLIENTS: [(&str, &str); 4] = [
    ("Acme", "ACME Ltd."),
    ("Globex", "Globex Inc."),
    ("Initech", "INITECH Ltd."),
    ("Hooli", "Hooli"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmountStyle {
    European,
    American,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    document: String,
    vendor: &'static str,
    vendor_raw: String,
    client: &'static str,
    client_raw: &'static str,
    date_label: &'static str,
    date_text: String,
    date_iso: String,
    items: Vec<(&'static str, i64)>,
    subtotal: i64,
    tip: i64,
    total: i64,
    style: AmountStyle,
}

impl Receipt {
    pub fn generate(rng: &mut Rng, number: u64) -> Self {
        let year = if rng.chance(2) { 2025 } else { 2026 };
        let month = rng.between(1, 12);
        let day = rng.between(1, 28);
        let date_text = date_text(rng, day, month, year);
        let (vendor, vendor_raw) = vendor(rng);
        let (client, client_raw) = client(rng);
        let date_label = if rng.chance(3) {
            "Issue date:"
        } else {
            "Date:"
        };
        let style = if rng.chance(2) {
            AmountStyle::European
        } else {
            AmountStyle::American
        };
        let item_count = rng.between(1, 3);
        let items: Vec<(&'static str, i64)> = (0..item_count)
            .map(|_| {
                let name = ITEMS
                    .get(rng.index(ITEMS.len()))
                    .copied()
                    .unwrap_or(ITEMS[0]);
                let cents = i64::try_from(rng.between(120, 45_000)).unwrap_or(0);
                (name, cents)
            })
            .collect();
        let subtotal: i64 = items.iter().map(|(_, cents)| cents).sum();
        let tip_percent = if rng.chance(4) { 0 } else { 10 };
        let tip = subtotal * tip_percent / 100;
        Self {
            document: format!("FAC-{year}-{number:05}"),
            vendor,
            vendor_raw,
            client,
            client_raw,
            date_label,
            date_text,
            date_iso: format!("{year:04}-{month:02}-{day:02}"),
            items,
            subtotal,
            tip,
            total: subtotal + tip,
            style,
        }
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("Document: {}", self.document),
            format!("Vendor: {}", self.vendor_raw),
            format!("Client: {}", self.client_raw),
            format!("{} {}", self.date_label, self.date_text),
        ];
        for (name, cents) in &self.items {
            lines.push(format!("{name}: {}", format_amount(*cents, self.style)));
        }
        lines.push(format!(
            "SUBTOTAL: {}",
            format_amount(self.subtotal, self.style)
        ));
        lines.push(format!("TIP: {}", format_amount(self.tip, self.style)));
        lines.push(format!(
            "TOTAL DUE: {}",
            format_amount(self.total, self.style)
        ));
        lines
    }

    pub fn truth(&self) -> Truth {
        Truth::new(std::collections::BTreeMap::from([
            ("date".to_owned(), self.date_iso.clone()),
            ("vendor".to_owned(), self.vendor.to_owned()),
            ("client".to_owned(), self.client.to_owned()),
            ("total".to_owned(), self.total.to_string()),
        ]))
    }
}

pub fn format_amount(cents: i64, style: AmountStyle) -> String {
    let units = (cents / 100).to_string();
    let fraction = cents % 100;
    let (thousands, decimal) = match style {
        AmountStyle::European => ('.', ','),
        AmountStyle::American => (',', '.'),
    };
    let mut grouped = String::new();
    for (index, digit) in units.chars().enumerate() {
        if index > 0 && (units.len() - index).is_multiple_of(3) {
            grouped.push(thousands);
        }
        grouped.push(digit);
    }
    format!("{grouped}{decimal}{fraction:02}")
}

fn date_text(rng: &mut Rng, day: u64, month: u64, year: u64) -> String {
    match rng.below(5) {
        0 => format!("{day:02}/{month:02}/{year}"),
        1 => format!("{day:02}-{month:02}-{year}"),
        2 => format!("{day:02}.{month:02}.{year}"),
        3 => format!("{day} {} {year}", month_name(&MONTHS_SHORT, month)),
        _ => format!("{day} {} {year}", month_name(&MONTHS_LONG, month)),
    }
}

fn month_name(names: &[&'static str; 12], month: u64) -> &'static str {
    usize::try_from(month.saturating_sub(1))
        .ok()
        .and_then(|index| names.get(index).copied())
        .unwrap_or("")
}

fn vendor(rng: &mut Rng) -> (&'static str, String) {
    match rng.below(10) {
        0..=2 => ("Amazon", format!("AMZN Mktp US*{}", suffix(rng))),
        3 => ("Amazon", format!("AMAZON.COM*{}", suffix(rng))),
        4 | 5 => ("FreshMart", "FreshMart".to_owned()),
        6 => ("Carrefour", "CARREFOUR HYPER".to_owned()),
        7 => ("Shell", "SHELL STATIONS".to_owned()),
        8 => ("Eversource", "EVERSOURCE CUSTOMERS".to_owned()),
        _ => ("Zara", "ZARA SPAIN SA".to_owned()),
    }
}

fn suffix(rng: &mut Rng) -> String {
    (0..3)
        .map(|_| {
            let index = rng.index(SUFFIX_ALPHABET.len());
            char::from(SUFFIX_ALPHABET.get(index).copied().unwrap_or(b'X'))
        })
        .collect()
}

fn client(rng: &mut Rng) -> (&'static str, &'static str) {
    CLIENTS
        .get(rng.index(CLIENTS.len()))
        .copied()
        .unwrap_or(("Acme", "ACME Ltd."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_follow_the_selected_separators() {
        assert_eq!(format_amount(123_450, AmountStyle::European), "1.234,50");
        assert_eq!(format_amount(123_450, AmountStyle::American), "1,234.50");
        assert_eq!(format_amount(1_250, AmountStyle::European), "12,50");
        assert_eq!(format_amount(5, AmountStyle::American), "0.05");
    }

    #[test]
    fn receipt_lines_put_subtotal_and_tip_before_the_total() {
        let mut rng = Rng::new(7);
        let receipt = Receipt::generate(&mut rng, 1);
        let lines = receipt.lines();
        let total_index = lines.iter().position(|line| line.starts_with("TOTAL DUE:"));
        let subtotal_index = lines.iter().position(|line| line.starts_with("SUBTOTAL:"));
        let tip_index = lines.iter().position(|line| line.starts_with("TIP:"));
        assert!(subtotal_index < tip_index);
        assert!(tip_index < total_index);
    }
}
