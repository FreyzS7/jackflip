//! Platform-independent decisions. No Win32 here, so every rule is unit-tested on any OS.

/// What Windows says an endpoint physically is (`PKEY_AudioEndpoint_FormFactor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFactor {
    Speakers,
    Headphones,
    Headset,
    Other,
}

impl FormFactor {
    /// Maps the raw `EndpointFormFactor` value.
    pub fn from_raw(v: u32) -> Self {
        match v {
            1 => Self::Speakers,
            3 => Self::Headphones,
            5 => Self::Headset,
            _ => Self::Other,
        }
    }
}

/// An active render endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub form: FormFactor,
}

/// The three default-device roles Windows keeps separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Console,
    Multimedia,
    Communications,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Console, Role::Multimedia, Role::Communications];
}

/// Current default render endpoint id per role.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Defaults {
    pub console: Option<String>,
    pub multimedia: Option<String>,
    pub communications: Option<String>,
}

impl Defaults {
    pub fn is_default_anywhere(&self, id: &str) -> bool {
        [&self.console, &self.multimedia, &self.communications]
            .iter()
            .any(|d| d.as_deref() == Some(id))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Speaker,
    Headset,
}

impl Slot {
    pub fn label(self) -> &'static str {
        match self {
            Slot::Speaker => "Speaker",
            Slot::Headset => "Headset",
        }
    }
}

/// The two pinned endpoints the click flips between.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pair {
    pub speaker: Option<String>,
    pub headset: Option<String>,
}

impl Pair {
    pub fn get(&self, slot: Slot) -> Option<&str> {
        match slot {
            Slot::Speaker => self.speaker.as_deref(),
            Slot::Headset => self.headset.as_deref(),
        }
    }

    /// Which slot `id` is pinned to, if any.
    pub fn slot_of(&self, id: Option<&str>) -> Option<Slot> {
        let id = id?;
        if self.speaker.as_deref() == Some(id) {
            Some(Slot::Speaker)
        } else if self.headset.as_deref() == Some(id) {
            Some(Slot::Headset)
        } else {
            None
        }
    }

    /// Pins `id` to `slot`. Pinning the device that sits in the other slot swaps the two,
    /// so the pair never ends up pointing at one device twice.
    pub fn pin(&self, slot: Slot, id: &str) -> Pair {
        let mut next = self.clone();
        let (this, other) = match slot {
            Slot::Speaker => (&mut next.speaker, &mut next.headset),
            Slot::Headset => (&mut next.headset, &mut next.speaker),
        };
        if other.as_deref() == Some(id) {
            *other = this.take();
        }
        *this = Some(id.to_owned());
        next
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Toggle {
    Switch { to: String, slot: Slot },
    NotConfigured,
    Unavailable(Slot),
}

/// What one click does.
///
/// * on the headset → speaker, on the speaker → headset;
/// * on anything else (monitor, virtual device…) → speaker, or headset if the speaker is gone;
/// * never switches to an endpoint that is not active (unplugged, disabled, not present).
pub fn toggle(pair: &Pair, current: Option<&str>, active: &[Device]) -> Toggle {
    let (Some(speaker), Some(headset)) = (pair.speaker.as_deref(), pair.headset.as_deref()) else {
        return Toggle::NotConfigured;
    };
    let is_active = |id: &str| active.iter().any(|d| d.id == id);
    let switch = |id: &str, slot| Toggle::Switch {
        to: id.to_owned(),
        slot,
    };
    match pair.slot_of(current) {
        Some(Slot::Headset) if is_active(speaker) => switch(speaker, Slot::Speaker),
        Some(Slot::Headset) => Toggle::Unavailable(Slot::Speaker),
        Some(Slot::Speaker) if is_active(headset) => switch(headset, Slot::Headset),
        Some(Slot::Speaker) => Toggle::Unavailable(Slot::Headset),
        None if is_active(speaker) => switch(speaker, Slot::Speaker),
        None if is_active(headset) => switch(headset, Slot::Headset),
        None => Toggle::Unavailable(Slot::Speaker),
    }
}

/// Roles that disagree with Console and must follow it when "keep roles together" is on.
pub fn roles_to_align(d: &Defaults) -> Vec<Role> {
    let Some(console) = d.console.as_deref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if d.multimedia.as_deref() != Some(console) {
        out.push(Role::Multimedia);
    }
    if d.communications.as_deref() != Some(console) {
        out.push(Role::Communications);
    }
    out
}

/// First-run guess: a Speakers endpoint and a Headphones/Headset endpoint, preferring ones
/// Windows already uses as a default for any role, then enumeration order.
pub fn auto_pair(active: &[Device], d: &Defaults) -> Pair {
    let best = |accept: &dyn Fn(FormFactor) -> u8| -> Option<String> {
        let mut pick: Option<(&Device, u8)> = None;
        for dev in active {
            let base = accept(dev.form);
            if base == 0 {
                continue;
            }
            let score = base
                + if d.is_default_anywhere(&dev.id) {
                    10
                } else {
                    0
                };
            if pick.is_none_or(|(_, s)| score > s) {
                pick = Some((dev, score));
            }
        }
        pick.map(|(dev, _)| dev.id.clone())
    };
    let speaker = best(&|f| u8::from(f == FormFactor::Speakers));
    let headset = best(&|f| match f {
        FormFactor::Headphones => 2,
        FormFactor::Headset => 1,
        _ => 0,
    });
    Pair { speaker, headset }
}

/// Ignore a select that lands inside the double-click window after a flip, so a double
/// click (or Enter's repeated NIN_KEYSELECT) never flips twice.
pub fn is_echo_click(now_ms: u64, last_flip_ms: Option<u64>, double_click_ms: u32) -> bool {
    last_flip_ms.is_some_and(|last| now_ms >= last && now_ms - last < u64::from(double_click_ms))
}

/// Menu text with `&` escaped so names like "Bang & Olufsen" don't turn into mnemonics.
pub fn menu_label(name: &str) -> String {
    name.replace('&', "&&")
}

/// UTF-16, NUL-terminated, cut to fit a fixed buffer of `cap` units without splitting a
/// surrogate pair.
pub fn to_wide_fixed(s: &str, cap: usize) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::with_capacity(cap);
    for ch in s.chars() {
        let mut buf = [0u16; 2];
        let enc = ch.encode_utf16(&mut buf);
        if out.len() + enc.len() > cap.saturating_sub(1) {
            break;
        }
        out.extend_from_slice(enc);
    }
    out.push(0);
    out
}

/// Tray tooltip text.
pub fn tooltip(slot: Option<Slot>, device_name: Option<&str>) -> String {
    match (slot, device_name) {
        (Some(s), Some(n)) => format!("jackflip · {}\n{}", s.label(), n),
        (None, Some(n)) => format!("jackflip · {n}\nClick to flip to Speaker"),
        (_, None) => "jackflip · no output device".to_owned(),
    }
}

/// `StartupApproved\Run` value: missing or an even first byte means enabled; odd means the
/// user turned it off in Task Manager / Settings.
pub fn startup_approved(bytes: Option<&[u8]>) -> bool {
    match bytes {
        None | Some([]) => true,
        Some([first, ..]) => first & 1 == 0,
    }
}

/// The command line stored in the Run key.
pub fn run_command(exe: &str) -> String {
    format!("\"{exe}\"")
}

/// Whether a Run-key command points at `exe` (case-insensitive, quotes optional).
pub fn run_points_to(command: &str, exe: &str) -> bool {
    let cmd = command.trim();
    let path = if let Some(rest) = cmd.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        cmd
    };
    path.eq_ignore_ascii_case(exe) || path.to_lowercase() == exe.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, form: FormFactor) -> Device {
        Device {
            id: id.into(),
            name: format!("name-{id}"),
            form,
        }
    }

    fn pair() -> Pair {
        Pair {
            speaker: Some("spk".into()),
            headset: Some("hs".into()),
        }
    }

    fn both() -> Vec<Device> {
        vec![
            dev("spk", FormFactor::Speakers),
            dev("hs", FormFactor::Headphones),
        ]
    }

    #[test]
    fn flips_between_pair() {
        assert_eq!(
            toggle(&pair(), Some("spk"), &both()),
            Toggle::Switch {
                to: "hs".into(),
                slot: Slot::Headset
            }
        );
        assert_eq!(
            toggle(&pair(), Some("hs"), &both()),
            Toggle::Switch {
                to: "spk".into(),
                slot: Slot::Speaker
            }
        );
    }

    #[test]
    fn unknown_current_goes_to_speaker_then_headset() {
        assert_eq!(
            toggle(&pair(), Some("monitor"), &both()),
            Toggle::Switch {
                to: "spk".into(),
                slot: Slot::Speaker
            }
        );
        let only_hs = vec![dev("hs", FormFactor::Headphones)];
        assert_eq!(
            toggle(&pair(), None, &only_hs),
            Toggle::Switch {
                to: "hs".into(),
                slot: Slot::Headset
            }
        );
        assert_eq!(
            toggle(&pair(), None, &[]),
            Toggle::Unavailable(Slot::Speaker)
        );
    }

    #[test]
    fn never_switches_to_inactive_endpoint() {
        let only_spk = vec![dev("spk", FormFactor::Speakers)];
        assert_eq!(
            toggle(&pair(), Some("spk"), &only_spk),
            Toggle::Unavailable(Slot::Headset)
        );
        let only_hs = vec![dev("hs", FormFactor::Headphones)];
        assert_eq!(
            toggle(&pair(), Some("hs"), &only_hs),
            Toggle::Unavailable(Slot::Speaker)
        );
    }

    #[test]
    fn not_configured_until_both_pinned() {
        let half = Pair {
            speaker: Some("spk".into()),
            headset: None,
        };
        assert_eq!(toggle(&half, Some("spk"), &both()), Toggle::NotConfigured);
        assert_eq!(
            toggle(&Pair::default(), None, &both()),
            Toggle::NotConfigured
        );
    }

    #[test]
    fn pin_swaps_instead_of_duplicating() {
        let p = pair().pin(Slot::Speaker, "hs");
        assert_eq!(p.speaker.as_deref(), Some("hs"));
        assert_eq!(p.headset.as_deref(), Some("spk"));
        let p = pair().pin(Slot::Headset, "other");
        assert_eq!(p.headset.as_deref(), Some("other"));
        assert_eq!(p.speaker.as_deref(), Some("spk"));
        let p = Pair::default().pin(Slot::Headset, "x");
        assert_eq!(p.headset.as_deref(), Some("x"));
        assert_eq!(p.speaker, None);
    }

    #[test]
    fn align_follows_console() {
        let split = Defaults {
            console: Some("hs".into()),
            multimedia: Some("hs".into()),
            communications: Some("spk".into()),
        };
        assert_eq!(roles_to_align(&split), vec![Role::Communications]);
        let same = Defaults {
            console: Some("a".into()),
            multimedia: Some("a".into()),
            communications: Some("a".into()),
        };
        assert!(roles_to_align(&same).is_empty());
        assert!(roles_to_align(&Defaults::default()).is_empty());
        let none_else = Defaults {
            console: Some("a".into()),
            ..Defaults::default()
        };
        assert_eq!(
            roles_to_align(&none_else),
            vec![Role::Multimedia, Role::Communications]
        );
    }

    /// Mirrors the endpoints recon.exe found on the author's PC (Dec 2026).
    #[test]
    fn auto_pair_prefers_defaults_like_on_real_machine() {
        let active = vec![
            dev("mi-monitor", FormFactor::Other),
            dev("audiorelay", FormFactor::Other),
            dev("realtek-front", FormFactor::Headphones),
            dev("controller", FormFactor::Headset),
            dev("soundtech", FormFactor::Speakers),
            dev("realtek-rear", FormFactor::Speakers),
        ];
        let d = Defaults {
            console: Some("realtek-front".into()),
            multimedia: Some("realtek-front".into()),
            communications: Some("realtek-rear".into()),
        };
        let p = auto_pair(&active, &d);
        assert_eq!(p.speaker.as_deref(), Some("realtek-rear"));
        assert_eq!(p.headset.as_deref(), Some("realtek-front"));
    }

    #[test]
    fn auto_pair_without_defaults_uses_order_and_prefers_headphones() {
        let active = vec![
            dev("headset", FormFactor::Headset),
            dev("spk1", FormFactor::Speakers),
            dev("phones", FormFactor::Headphones),
            dev("spk2", FormFactor::Speakers),
        ];
        let p = auto_pair(&active, &Defaults::default());
        assert_eq!(p.speaker.as_deref(), Some("spk1"));
        assert_eq!(p.headset.as_deref(), Some("phones"));
        assert_eq!(auto_pair(&[], &Defaults::default()), Pair::default());
    }

    #[test]
    fn echo_click_window() {
        assert!(!is_echo_click(1000, None, 500));
        assert!(is_echo_click(1300, Some(1000), 500));
        assert!(!is_echo_click(1500, Some(1000), 500));
        assert!(!is_echo_click(10, Some(1000), 500));
    }

    #[test]
    fn labels_and_wide_strings() {
        assert_eq!(menu_label("Bang & Olufsen"), "Bang && Olufsen");
        let w = to_wide_fixed("abc", 128);
        assert_eq!(w, vec![97, 98, 99, 0]);
        let long = "x".repeat(300);
        assert_eq!(to_wide_fixed(&long, 128).len(), 128);
        // 🎧 is a surrogate pair; it must not be cut in half.
        let s = format!("{}🎧", "a".repeat(126));
        let w = to_wide_fixed(&s, 128);
        assert_eq!(w.len(), 127);
        assert_eq!(*w.last().unwrap(), 0);
        assert!(char::decode_utf16(w[..w.len() - 1].iter().copied()).all(|c| c.is_ok()));
    }

    #[test]
    fn tooltip_text() {
        assert_eq!(
            tooltip(Some(Slot::Headset), Some("Front")),
            "jackflip · Headset\nFront"
        );
        assert!(tooltip(None, Some("Mi Monitor")).starts_with("jackflip · Mi Monitor"));
        assert_eq!(tooltip(None, None), "jackflip · no output device");
    }

    #[test]
    fn startup_approved_bytes() {
        assert!(startup_approved(None));
        assert!(startup_approved(Some(&[])));
        assert!(startup_approved(Some(&[0x02, 0, 0])));
        assert!(startup_approved(Some(&[0x06])));
        assert!(!startup_approved(Some(&[0x03, 1, 2])));
        assert!(!startup_approved(Some(&[0x07])));
    }

    #[test]
    fn run_command_matching() {
        let exe = r"E:\devtools\jackflip\v0.1.0\app\jackflip.exe";
        let cmd = run_command(exe);
        assert_eq!(cmd, format!("\"{exe}\""));
        assert!(run_points_to(&cmd, exe));
        assert!(run_points_to(&cmd.to_uppercase(), exe));
        assert!(run_points_to(exe, exe));
        assert!(!run_points_to(r#""C:\old\jackflip.exe""#, exe));
        assert!(run_points_to(&format!("{cmd} --toggle"), exe));
    }

    #[test]
    fn form_factor_mapping() {
        assert_eq!(FormFactor::from_raw(1), FormFactor::Speakers);
        assert_eq!(FormFactor::from_raw(3), FormFactor::Headphones);
        assert_eq!(FormFactor::from_raw(5), FormFactor::Headset);
        assert_eq!(FormFactor::from_raw(9), FormFactor::Other);
    }
}
