//! Parser argumen CLI Kamera Pro.
//!
//! Mendukung bentuk `--kunci nilai`, `--kunci=nilai`, dan flag boolean
//! (`--watermark`, `--synthetic`, ...) tanpa dependensi eksternal.

use std::collections::BTreeMap;

/// Flag yang tidak pernah mengambil token berikutnya sebagai nilai.
pub const BOOLEAN_FLAGS: &[&str] = &[
    "help",
    "h",
    "version",
    "synthetic",
    "test",
    "watermark",
    "overlay",
    "overlays",
    "zebra",
    "peaking",
    "histogram",
    "no-histogram",
    "grid-overlay",
    "verbose",
    "force",
];

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    /// Perintah utama (token non-flag pertama).
    pub command: String,
    /// Argumen posisi setelah perintah.
    pub positionals: Vec<String>,
    /// Flag boolean yang aktif.
    pub flags: Vec<String>,
    /// Opsi bernilai (`--mode manual`, `--width 640`, ...).
    pub values: BTreeMap<String, String>,
}

impl Args {
    pub fn parse<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = String>,
    {
        let tokens: Vec<String> = iter.into_iter().collect();
        let mut args = Args::default();
        let mut only_positionals = false;
        let mut i = 0;
        while i < tokens.len() {
            let tok = &tokens[i];
            if !only_positionals && tok == "--" {
                only_positionals = true;
                i += 1;
                continue;
            }
            let is_flag = !only_positionals
                && (tok.starts_with("--") || (tok.starts_with('-') && tok.len() == 2));
            if is_flag {
                let raw = tok.trim_start_matches('-');
                if let Some((key, value)) = raw.split_once('=') {
                    args.values.insert(key.to_string(), value.to_string());
                } else {
                    let key = raw.to_string();
                    let is_boolean = BOOLEAN_FLAGS.contains(&key.as_str());
                    let next = tokens.get(i + 1);
                    match next {
                        Some(value) if !is_boolean && !value.starts_with('-') => {
                            args.values.insert(key, value.clone());
                            i += 1;
                        }
                        _ => args.flags.push(key),
                    }
                }
            } else if args.command.is_empty() {
                args.command = tok.clone();
            } else {
                args.positionals.push(tok.clone());
            }
            i += 1;
        }
        args
    }

    /// True bila flag boolean `name` aktif (atau diberi nilai true/1/yes).
    pub fn flag(&self, name: &str) -> bool {
        if self.flags.iter().any(|f| f == name) {
            return true;
        }
        matches!(
            self.values.get(name).map(|s| s.to_lowercase()),
            Some(ref v) if matches!(v.as_str(), "true" | "1" | "yes" | "ya" | "on")
        )
    }

    /// Nilai opsi `name` apa adanya.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(|s| s.as_str())
    }

    /// Nilai opsi `name` atau default.
    pub fn value_or<'a>(&'a self, name: &str, default: &'a str) -> &'a str {
        self.value(name).unwrap_or(default)
    }

    /// Opsi bilangan bulat tak bertanda.
    pub fn u32_opt(&self, name: &str) -> Result<Option<u32>, String> {
        match self.value(name) {
            None => Ok(None),
            Some(raw) => raw
                .parse::<u32>()
                .map(Some)
                .map_err(|_| format!("--{name} harus bilangan bulat >= 0, bukan '{raw}'")),
        }
    }

    /// Opsi bilangan pecahan.
    pub fn f32_opt(&self, name: &str) -> Result<Option<f32>, String> {
        match self.value(name) {
            None => Ok(None),
            Some(raw) => raw
                .parse::<f32>()
                .map(Some)
                .map_err(|_| format!("--{name} harus angka, bukan '{raw}'")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(input: &[&str]) -> Args {
        Args::parse(input.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_command_flags_and_values() {
        let a = parse(&[
            "capture",
            "--mode",
            "manual",
            "--iso=800",
            "--watermark",
            "--dir",
            "/tmp/x",
        ]);
        assert_eq!(a.command, "capture");
        assert_eq!(a.value("mode"), Some("manual"));
        assert_eq!(a.value("iso"), Some("800"));
        assert!(a.flag("watermark"));
        assert_eq!(a.value("dir"), Some("/tmp/x"));
    }

    #[test]
    fn boolean_flag_does_not_eat_next_positional() {
        let a = parse(&["--synthetic", "capture", "extra"]);
        assert!(a.flag("synthetic"));
        assert_eq!(a.command, "capture");
        assert_eq!(a.positionals, vec!["extra".to_string()]);
    }

    #[test]
    fn missing_value_is_flag_and_double_dash_stops_flags() {
        let a = parse(&["capture", "--mode", "--watermark", "--", "-bukan-flag"]);
        assert!(a.flag("mode"));
        assert!(a.flag("watermark"));
        assert_eq!(a.positionals, vec!["-bukan-flag".to_string()]);
    }

    #[test]
    fn numeric_parsing_reports_clear_errors() {
        let a = parse(&["capture", "--width", "abc", "--shutter", "0.01"]);
        assert!(a.u32_opt("width").unwrap_err().contains("--width"));
        assert_eq!(a.f32_opt("shutter").unwrap(), Some(0.01));
        assert_eq!(a.u32_opt("height").unwrap(), None);
    }

    #[test]
    fn help_and_unknown_commands_parse() {
        assert_eq!(parse(&["help"]).command, "help");
        assert_eq!(parse(&["--help"]).flag("help"), true);
    }
}
