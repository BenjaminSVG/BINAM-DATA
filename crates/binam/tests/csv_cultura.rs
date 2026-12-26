//! Type inference per culture. Expected readings come from the M engine of Desktop (oracle/m/14_inferencia_tipos.txt,
//! notes/13-inferencia-tipos.md): Table.TransformColumnTypes with Culture, Text.InferNumberType.
use dax_eval::Value;
use binam::infer::ColType;
use binam::parse_csv_typed;

fn typed(cell: &str, culture: &str) -> (ColType, Value) {
    let mut c = parse_csv_typed(&format!("c\n{cell}"), culture).unwrap();
    let (_, t, v) = c.remove(0);
    (t, v.into_iter().next().unwrap())
}
fn day(y: i64, m: i64, d: i64) -> i64 {
    // 1970-01-01 based; only the dates used below
    let days = [(2024, 1, 2, 19724), (2024, 2, 1, 19754), (2024, 1, 13, 19735), (1899, 12, 30, -25569)];
    days.iter().find(|x| (x.0, x.1, x.2) == (y, m, d)).unwrap().3 * 86400
}

#[test]
fn es_es_numbers() {
    assert_eq!(typed("1,5", "es-ES"), (ColType::Decimal, Value::Num(1.5)));
    assert_eq!(typed("1.234", "es-ES"), (ColType::Int64, Value::Num(1234.0)));
    assert_eq!(typed("1.5", "es-ES"), (ColType::Int64, Value::Num(15.0)));
    assert_eq!(typed("1.234,56", "es-ES"), (ColType::Decimal, Value::Num(1234.56)));
    assert_eq!(typed("12,5%", "es-ES"), (ColType::Percentage, Value::Num(0.125)));
    assert_eq!(typed("5,00 €", "es-ES"), (ColType::Currency, Value::Num(5.0)));
    assert_eq!(typed("€5", "es-ES"), (ColType::Currency, Value::Num(5.0)));
    assert_eq!(typed("1,5e3", "es-ES"), (ColType::Int64, Value::Num(1500.0)));
    assert_eq!(typed("(12)", "es-ES"), (ColType::Int64, Value::Num(-12.0)));
    for text in ["$5", "1,234.56", "1 234", "1 234,5", "1,2,3", "-.5"] {
        assert_eq!(typed(text, "es-ES").0, ColType::Text, "{text} is not a number in es-ES");
    }
}

#[test]
fn en_us_numbers() {
    assert_eq!(typed("1,5", "en-US"), (ColType::Int64, Value::Num(15.0)));
    assert_eq!(typed("1.234", "en-US"), (ColType::Decimal, Value::Num(1.234)));
    assert_eq!(typed("1,234.56", "en-US"), (ColType::Decimal, Value::Num(1234.56)));
    assert_eq!(typed("$5", "en-US"), (ColType::Currency, Value::Num(5.0)));
    assert_eq!(typed("12.0", "en-US"), (ColType::Int64, Value::Num(12.0)));
    assert_eq!(typed("12%", "en-US"), (ColType::Percentage, Value::Num(0.12)));
    assert_eq!(typed("12,5%", "en-US"), (ColType::Percentage, Value::Num(1.25)));
    assert_eq!(typed("-.5", "en-US"), (ColType::Decimal, Value::Num(-0.5)));
    for text in ["€5", "5 €", "1.234,56", "1 234"] {
        assert_eq!(typed(text, "en-US").0, ColType::Text, "{text} is not a number in en-US");
    }
}

#[test]
fn mixed_number_kinds() {
    let col = |csv: &str, cul: &str| parse_csv_typed(&format!("c\n{csv}"), cul).unwrap().remove(0).1;
    assert_eq!(col("1\n2.5", "en-US"), ColType::Decimal);
    assert_eq!(col("1\n2", "en-US"), ColType::Int64);
    assert_eq!(col("$1\n2", "en-US"), ColType::Currency);
    assert_eq!(col("1%\n2", "en-US"), ColType::Decimal);
    assert_eq!(col("1\nx", "en-US"), ColType::Text);
}

#[test]
fn day_month_order_follows_the_culture() {
    assert_eq!(typed("02/01/2024", "es-ES"), (ColType::Date, Value::Date(day(2024, 1, 2))));
    assert_eq!(typed("02/01/2024", "en-US"), (ColType::Date, Value::Date(day(2024, 2, 1))));
    assert_eq!(typed("13/01/2024", "es-ES"), (ColType::Date, Value::Date(day(2024, 1, 13))));
    assert_eq!(typed("01/13/2024", "en-US"), (ColType::Date, Value::Date(day(2024, 1, 13))));
    assert_eq!(typed("13/01/2024", "en-US").0, ColType::Text);
    assert_eq!(typed("01/13/2024", "es-ES").0, ColType::Text);
    assert_eq!(typed("2/1/24", "es-ES"), (ColType::Date, Value::Date(day(2024, 1, 2))));
    assert_eq!(typed("02-01-2024", "es-ES"), (ColType::Date, Value::Date(day(2024, 1, 2))));
    assert_eq!(typed("2.1.2024", "es-ES"), (ColType::Date, Value::Date(day(2024, 1, 2))));
    assert_eq!(typed("2024/01/02", "en-US"), (ColType::Date, Value::Date(day(2024, 1, 2))));
    assert_eq!(typed("2 de enero de 2024", "es-ES"), (ColType::Date, Value::Date(day(2024, 1, 2))));
    assert_eq!(typed("2 Jan 2024", "en-US"), (ColType::Date, Value::Date(day(2024, 1, 2))));
    assert_eq!(typed("20240102", "en-US").0, ColType::Int64, "digits only are a whole number, not a date");
}

#[test]
fn date_time_and_time_types() {
    let secs = 15 * 3600 + 4 * 60 + 5;
    assert_eq!(typed("2024-01-02 15:04:05", "es-ES"), (ColType::DateTime, Value::Date(day(2024, 1, 2) + secs)));
    assert_eq!(typed("2024-01-02T15:04:05", "en-US"), (ColType::DateTime, Value::Date(day(2024, 1, 2) + secs)));
    assert_eq!(typed("02/01/2024 15:04:05", "es-ES"), (ColType::DateTime, Value::Date(day(2024, 1, 2) + secs)));
    // 1/2/2024 3:04 PM: es-ES reads 1 February
    assert_eq!(typed("1/2/2024 3:04 PM", "es-ES"), (ColType::DateTime, Value::Date(day(2024, 2, 1) + 15 * 3600 + 240)));
    assert_eq!(typed("15:04", "es-ES"), (ColType::Time, Value::Date(day(1899, 12, 30) + 15 * 3600 + 240)));
    assert_eq!(typed("3:04 PM", "en-US"), (ColType::Time, Value::Date(day(1899, 12, 30) + 15 * 3600 + 240)));
    assert_eq!(typed("2024-01-02T15:04:05+02:00", "en-US"), (ColType::DateTimeZone, Value::Date(day(2024, 1, 2) + 13 * 3600 + 245)));
    for text in ["24:00", "25:00", "3:04 p. m.", "2 ene 2024", "PT1H"] {
        assert_eq!(typed(text, "es-ES").0, ColType::Text, "{text}");
    }
    // a date column with one date-time is date/time; a time mixed with a date is text
    let col = |csv: &str| parse_csv_typed(&format!("c\n{csv}"), "en-US").unwrap().remove(0).1;
    assert_eq!(col("2024-01-02\n2024-01-03 10:00"), ColType::DateTime);
    assert_eq!(col("2024-01-02\n10:00"), ColType::Text);
}

#[test]
fn logical_blank_header_and_text() {
    let c = parse_csv_typed("a;b;c;a\ntrue;;x ;1\nFALSE;;;2\n", "es-ES").unwrap();
    assert_eq!(c.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "a_1"]);
    assert_eq!(c[0].1, ColType::Bool);
    assert_eq!(c[1].1, ColType::Text, "an empty column stays text");
    assert_eq!(c[2].2[0], Value::Str("x ".into()), "text is kept as written");
    assert_eq!(c[2].2[1], Value::Blank);
    assert_eq!(c[3].1, ColType::Int64);
    // a lone blank line is a row of nulls (Csv.Document keeps it); yes/1/0 are not logical
    let c = parse_csv_typed("a;b\n1;yes\n\n3;0\n", "es-ES").unwrap();
    assert_eq!(c[0].2, vec![Value::Num(1.0), Value::Blank, Value::Num(3.0)]);
    assert_eq!(c[1].1, ColType::Text);
}

#[test]
fn currency_keeps_four_decimals() {
    assert_eq!(typed("$1.23456", "en-US"), (ColType::Currency, Value::Num(1.2346)));
}
