use super::*;

type Binding = (Modifiers, Key);

pub(super) fn parse(raw: &str) -> Option<Binding> {
    let mut mods = Modifiers::NONE;
    let mut parts = raw.split('+').map(str::trim);
    let name = parts.next_back()?;
    for m in parts {
        let flag: Modifiers = match m.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "meta" => Modifiers::COMMAND,
            "ctrl" | "control" => Modifiers::COMMAND,
            "alt" | "option" => Modifiers::ALT,
            "shift" => Modifiers::SHIFT,
            _ => return None,
        };
        mods = mods | flag;
    }
    let key = Key::from_name(name).or_else(|| {
        Key::ALL.iter().copied().find(|k| {
            k.name().eq_ignore_ascii_case(name) || format!("{k:?}").eq_ignore_ascii_case(name)
        })
    })?;
    Some((mods, key))
}

// Resolve only changed bindings. An explicit assignment takes priority over a default.
pub(super) fn consume(
    input: &mut egui::InputState,
    bindings: &[KeybindingEntry],
    mods: Modifiers,
    key: Key,
) -> bool {
    if !input
        .events
        .iter()
        .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
    {
        return false;
    }
    let requested = (mods, key);
    let mut actual = Some(requested);
    for b in bindings.iter().filter(|b| b.keys != b.default_keys) {
        if parse(&b.default_keys) == Some(requested) {
            actual = parse(&b.keys);
        }
    }
    let Some(target) = actual else { return false };
    if let Some(winner) = bindings
        .iter()
        .rev()
        .find(|b| b.keys != b.default_keys && parse(&b.keys) == Some(target))
    {
        if parse(&winner.default_keys) != Some(requested) {
            return false;
        }
    }
    let mut hit = false;
    input.events.retain(|ev| {
        if let egui::Event::Key {
            pressed: true,
            key,
            modifiers,
            ..
        } = ev
        {
            if *key == target.1 && modifiers.matches_exact(target.0) {
                hit = true;
                return false;
            }
        }
        true
    });
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn override_replaces_default_and_wins_conflict() {
        let bindings = load_keybindings_from_str(
            r#"[{"key":"ctrl+shift+x","command":"workbench.action.files.save"}]"#,
            &default_keybindings(),
        );
        let mut input = egui::InputState::default();
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let press = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        input.events = vec![press(Key::S, ctrl), press(Key::X, ctrl | Modifiers::SHIFT)];
        assert!(!consume(
            &mut input,
            &bindings,
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::X
        ));
        assert!(consume(&mut input, &bindings, Modifiers::COMMAND, Key::S));
        assert!(!consume(&mut input, &bindings, Modifiers::COMMAND, Key::S));
        assert_eq!(input.events.len(), 1);
    }
    #[test]
    fn defaults_parse_and_shift_does_not_trigger_unshifted_command() {
        for b in default_keybindings() {
            assert!(parse(&b.default_keys).is_some(), "{}", b.default_keys);
        }
        let mut input = egui::InputState::default();
        input.events.push(egui::Event::Key {
            key: Key::F5,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        });
        assert!(!consume(&mut input, &[], Modifiers::NONE, Key::F5));
        assert!(consume(&mut input, &[], Modifiers::SHIFT, Key::F5));
    }
}
