//! `config.ini` format. Pure text in, text out; file IO lives in the Windows layer.

use crate::logic::{Pair, Slot};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub pair: Pair,
    /// Last known names, so messages can name a pinned device even while it is unplugged.
    pub speaker_name: Option<String>,
    pub headset_name: Option<String>,
    pub keep_roles_together: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pair: Pair::default(),
            speaker_name: None,
            headset_name: None,
            keep_roles_together: true,
        }
    }
}

impl Settings {
    pub fn name(&self, slot: Slot) -> Option<&str> {
        match slot {
            Slot::Speaker => self.speaker_name.as_deref(),
            Slot::Headset => self.headset_name.as_deref(),
        }
    }

    pub fn set_name(&mut self, slot: Slot, name: Option<String>) {
        match slot {
            Slot::Speaker => self.speaker_name = name,
            Slot::Headset => self.headset_name = name,
        }
    }
}

/// Lenient: unknown keys, comments, blank and malformed lines are skipped, so a damaged
/// file degrades to defaults instead of failing.
pub fn parse(text: &str) -> Settings {
    let mut s = Settings::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let opt = || (!value.is_empty()).then(|| value.to_owned());
        match key.trim() {
            "speaker" => s.pair.speaker = opt(),
            "headset" => s.pair.headset = opt(),
            "speaker_name" => s.speaker_name = opt(),
            "headset_name" => s.headset_name = opt(),
            "keep_roles_together" => s.keep_roles_together = value != "0",
            _ => {}
        }
    }
    s
}

pub fn serialize(s: &Settings) -> String {
    let clean = |v: &Option<String>| {
        v.as_deref()
            .unwrap_or("")
            .replace(['\r', '\n'], " ")
            .trim()
            .to_owned()
    };
    format!(
        "# jackflip settings\nspeaker={}\nheadset={}\nspeaker_name={}\nheadset_name={}\nkeep_roles_together={}\n",
        clean(&s.pair.speaker),
        clean(&s.pair.headset),
        clean(&s.speaker_name),
        clean(&s.headset_name),
        u8::from(s.keep_roles_together),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings {
            pair: Pair {
                speaker: Some("{0.0.0.00000000}.{bf487d69-9848-49e4-8665-257fa4f01dc2}".into()),
                headset: Some("{0.0.0.00000000}.{68900d91-6799-493f-92c7-3411b156a99f}".into()),
            },
            speaker_name: Some("Speakers (Realtek(R) Audio)".into()),
            headset_name: Some("Realtek HD Audio 2nd output (Realtek(R) Audio)".into()),
            keep_roles_together: false,
        };
        assert_eq!(parse(&serialize(&s)), s);
    }

    #[test]
    fn damaged_file_degrades_to_defaults() {
        assert_eq!(parse(""), Settings::default());
        assert_eq!(
            parse("\u{0}\u{1}garbage\n==\n=x\nspeaker"),
            Settings::default()
        );
        let s = parse("speaker=abc\nunknown=1\nkeep_roles_together=0\nheadset=\n");
        assert_eq!(s.pair.speaker.as_deref(), Some("abc"));
        assert_eq!(s.pair.headset, None);
        assert!(!s.keep_roles_together);
    }

    #[test]
    fn names_with_equals_and_newlines() {
        let s = Settings {
            speaker_name: Some("A=B\r\nC".into()),
            ..Settings::default()
        };
        let back = parse(&serialize(&s));
        assert_eq!(back.speaker_name.as_deref(), Some("A=B  C"));
    }

    #[test]
    fn crlf_and_spaces_tolerated() {
        let s = parse("  speaker = x \r\n headset=y\r\n");
        assert_eq!(s.pair.speaker.as_deref(), Some("x"));
        assert_eq!(s.pair.headset.as_deref(), Some("y"));
    }
}
