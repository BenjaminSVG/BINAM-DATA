//! Cultures for number and date text: separators, standard patterns, month and day names.
//! The host configures the process default. Tests can override it on their own thread.

use std::cell::RefCell;

pub struct Culture {
    pub name: &'static str,
    pub dec: &'static str,
    pub grp: &'static str,
    pub date_sep: &'static str,
    pub time_sep: &'static str,
    pub short_date: &'static str,
    pub long_date: &'static str,
    pub short_time: &'static str,
    pub long_time: &'static str,
    pub month_day: &'static str,
    pub year_month: &'static str,
    pub am: &'static str,
    pub pm: &'static str,
    pub months: [&'static str; 12],
    pub months_abbr: [&'static str; 12],
    pub days: [&'static str; 7],
    pub days_abbr: [&'static str; 7],
}

const EN_M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const EN_MA: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const EN_D: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const EN_DA: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub static EN_US: Culture = Culture {
    name: "en-US", dec: ".", grp: ",", date_sep: "/", time_sep: ":", short_date: "M/d/yyyy", long_date: "dddd, MMMM d, yyyy", short_time: "h:mm tt", long_time: "h:mm:ss tt", month_day: "MMMM d", year_month: "MMMM yyyy",
    am: "AM", pm: "PM", months: EN_M, months_abbr: EN_MA, days: EN_D, days_abbr: EN_DA,
};

const ES_LC: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];

static EN_GB: Culture = Culture {
    name: "en-GB", dec: ".", grp: ",", date_sep: "/", time_sep: ":", short_date: "dd/MM/yyyy", long_date: "dd MMMM yyyy", short_time: "HH:mm", long_time: "HH:mm:ss", month_day: "d MMMM", year_month: "MMMM yyyy",
    am: "AM", pm: "PM", months: EN_M, months_abbr: EN_MA, days: EN_D, days_abbr: EN_DA,
};

static ES_MX: Culture = Culture {
    name: "es-MX", dec: ".", grp: ",", short_date: "dd/MM/yyyy",
    ..ES_ES
};

static ES_PE: Culture = Culture {
    name: "es-PE", dec: ".", grp: ",", date_sep: "/", time_sep: ":", short_date: "d/MM/yyyy", long_date: "dddd, d 'de' MMMM 'de' yyyy", short_time: "HH:mm", long_time: "HH:mm:ss", month_day: "d 'de' MMMM", year_month: "MMMM 'de' yyyy",
    am: "a.\u{202f}m.", pm: "p.\u{202f}m.",
    months: ["Enero", "Febrero", "Marzo", "Abril", "Mayo", "Junio", "Julio", "Agosto", "Setiembre", "Octubre", "Noviembre", "Diciembre"],
    months_abbr: ["Ene.", "Feb.", "Mar.", "Abr.", "May.", "Jun.", "Jul.", "Ago.", "Set.", "Oct.", "Nov.", "Dic."],
    days: ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
    days_abbr: ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
};

static ES_ES: Culture = Culture {
    name: "es-ES", dec: ",", grp: ".", date_sep: "/", time_sep: ":", short_date: "dd/MM/yyyy", long_date: "dddd, d 'de' MMMM 'de' yyyy", short_time: "H:mm", long_time: "H:mm:ss", month_day: "d 'de' MMMM", year_month: "MMMM 'de' yyyy",
    am: "", pm: "", months: ES_LC, months_abbr: ["ene.", "feb.", "mar.", "abr.", "may.", "jun.", "jul.", "ago.", "sep.", "oct.", "nov.", "dic."], days: ES_PE.days, days_abbr: ["do.", "lu.", "ma.", "mi.", "ju.", "vi.", "sá."],
};

static DE_DE: Culture = Culture {
    name: "de-DE", dec: ",", grp: ".", date_sep: ".", time_sep: ":", short_date: "dd.MM.yyyy", long_date: "dddd, d. MMMM yyyy", short_time: "HH:mm", long_time: "HH:mm:ss", month_day: "d. MMMM", year_month: "MMMM yyyy",
    am: "", pm: "",
    months: ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
    months_abbr: ["Jan", "Feb", "Mrz", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"],
    days: ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"],
    days_abbr: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
};

static FR_FR: Culture = Culture {
    name: "fr-FR", dec: ",", grp: "\u{202f}", date_sep: "/", time_sep: ":", short_date: "dd/MM/yyyy", long_date: "dddd d MMMM yyyy", short_time: "HH:mm", long_time: "HH:mm:ss", month_day: "d MMMM", year_month: "MMMM yyyy",
    am: "", pm: "",
    months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
    months_abbr: ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    days: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
    days_abbr: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
};

static IT_IT: Culture = Culture {
    name: "it-IT", dec: ",", grp: ".", date_sep: "/", time_sep: ":", short_date: "dd/MM/yyyy", long_date: "dddd d MMMM yyyy", short_time: "HH:mm", long_time: "HH:mm:ss", month_day: "d MMMM", year_month: "MMMM yyyy",
    am: "", pm: "",
    months: ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
    months_abbr: ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
    days: ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"],
    days_abbr: ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
};

static PT_BR: Culture = Culture {
    name: "pt-BR", dec: ",", grp: ".", date_sep: "/", time_sep: ":", short_date: "dd/MM/yyyy", long_date: "dddd, d 'de' MMMM 'de' yyyy", short_time: "HH:mm", long_time: "HH:mm:ss", month_day: "d 'de' MMMM", year_month: "MMMM 'de' yyyy",
    am: "", pm: "",
    months: ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
    months_abbr: ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"],
    days: ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"],
    days_abbr: ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"],
};

static HOST: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Configure the default before spawning query threads.
pub fn set_host_default(name: String) {
    let _ = HOST.set(name);
}

thread_local! {
    static DEFAULT: RefCell<String> = RefCell::new(HOST.get().cloned().unwrap_or_else(|| "en-US".to_string()));
}

/// Set the culture used when a function is called without one (the engine takes it from the machine).
pub fn set_default(name: &str) {
    DEFAULT.with(|d| *d.borrow_mut() = name.to_string());
}

impl Culture {
    /// Month names used when the format has a day (.NET genitive forms); only es-PE differs.
    pub fn months_gen(&self) -> [&'static str; 12] {
        if self.name == "es-PE" { ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "setiembre", "octubre", "noviembre", "diciembre"] } else { self.months }
    }
    pub fn pct(&self) -> &'static str {
        if matches!(self.name, "en-US" | "en-GB" | "it-IT" | "pt-BR") { "%" } else { " %" }
    }
    /// (symbol, after the number)
    pub fn cur(&self) -> (&'static str, bool) {
        match self.name { "en-US" | "es-MX" => ("$", false), "en-GB" => ("\u{a3}", false), "es-PE" => ("S/ ", false), "pt-BR" => ("R$ ", false), _ => (" \u{20ac}", true) }
    }
}

pub fn default_name() -> String {
    DEFAULT.with(|d| d.borrow().clone())
}

/// Culture by name; unknown names fall back on the language, then on en-US.
pub fn get(name: &str) -> &'static Culture {
    let n = name.to_lowercase();
    match n.as_str() {
        "en-us" | "en" => &EN_US,
        "en-gb" | "en-au" | "en-nz" | "en-ie" | "en-in" => &EN_GB,
        "es-mx" => &ES_MX,
        "es-pe" | "es-py" | "es-co" | "es-ar" | "es-cl" | "es-us" | "es-419" => &ES_PE,
        "es-es" | "es" => &ES_ES,
        "de-de" | "de" | "de-at" | "de-ch" => &DE_DE,
        "fr-fr" | "fr" | "fr-ca" | "fr-be" => &FR_FR,
        "it-it" | "it" => &IT_IT,
        "pt-br" | "pt" | "pt-pt" => &PT_BR,
        _ => match n.split('-').next().unwrap_or("") {
            "es" => &ES_ES,
            "de" => &DE_DE,
            "fr" => &FR_FR,
            "it" => &IT_IT,
            "pt" => &PT_BR,
            _ => &EN_US,
        },
    }
}

/// The culture named by an optional argument, or the process default.
pub fn arg(name: Option<&str>) -> &'static Culture {
    match name {
        Some(n) if !n.is_empty() => get(n),
        _ => get(&default_name()),
    }
}

/// Parse a number written in `c`'s format; group separators only in the integer part (what the engine accepts).
pub fn parse_number(s: &str, c: &Culture) -> Option<f64> {
    let mut t = s.trim();
    let paren = t.len() > 2 && t.starts_with('(') && t.ends_with(')');
    if paren {
        t = t[1..t.len() - 1].trim();
    }
    let (t, pct) = t.strip_suffix('%').map_or((t, false), |p| (p.trim_end(), true));
    let mut out = String::new();
    let (mut dec, mut exp, mut prev_digit) = (false, false, false);
    for (i, ch) in t.chars().enumerate() {
        if ch.is_ascii_digit() {
            out.push(ch);
            prev_digit = true;
            continue;
        }
        if (ch == '-' || ch == '+') && (i == 0 || out.ends_with('e')) {
            out.push(ch);
        } else if (ch == 'e' || ch == 'E') && !exp && prev_digit {
            exp = true;
            out.push('e');
        } else if c.dec.starts_with(ch) && !dec && !exp {
            dec = true;
            out.push('.');
        } else if c.grp.starts_with(ch) && !dec && !exp && prev_digit {
        } else {
            return None;
        }
        prev_digit = false;
    }
    let mut x: f64 = out.parse().ok()?;
    if paren {
        x = -x;
    }
    Some(if pct { x / 100.0 } else { x })
}

/// Result of `parse_number_ext`: value plus what the text looked like (percent sign, culture currency symbol).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumText {
    pub v: f64,
    pub pct: bool,
    pub cur: bool,
}

/// A number as `Number.FromText(x, culture)` reads it (oracle/m/14_inferencia_tipos.txt): sign before or after, parentheses,
/// the culture's own currency symbol before or after, percent, exponent, group separator only in the integer part.
pub fn parse_number_ext(s: &str, c: &Culture) -> Option<NumText> {
    let mut t = s.trim();
    let mut neg = false;
    if t.len() > 2 && t.starts_with('(') && t.ends_with(')') {
        neg = true;
        t = t[1..t.len() - 1].trim();
    } else if let Some(x) = t.strip_prefix('-') {
        neg = true;
        t = x.trim_start();
    } else if let Some(x) = t.strip_prefix('+') {
        t = x.trim_start();
    } else if let Some(x) = t.strip_suffix('-') {
        neg = true;
        t = x.trim_end();
    }
    let sym = c.cur().0.trim();
    let mut cur = false;
    if let Some(x) = t.strip_prefix(sym) {
        t = x.trim_start();
        cur = true;
    } else if let Some(x) = t.strip_suffix(sym) {
        t = x.trim_end();
        cur = true;
    }
    if t.is_empty() || t.starts_with(['-', '+', '(']) {
        return None;
    }
    let pct = t.ends_with('%');
    let v = parse_number(t, c)?;
    Some(NumText { v: if neg { -v } else { v }, pct, cur })
}
