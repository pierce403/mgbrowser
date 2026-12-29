//! Distinguish explicit Unicode scalars from native command keys.
use mg_browser::platform::translate_keysym;
use mg_chassis::{Browser, Key, scripts::DisabledScripts};
use mg_sparkle::paint::Fonts;
use std::sync::Arc;

fn browser() -> Browser {
    let path = std::env::var("MGBROWSER_FONT")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into());
    let fonts = Fonts::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let mut app = Browser::new(fonts, Arc::new(DisabledScripts));
    app.resize(1100, 600);
    app.navigate("chrome://history".into(), None, true);
    app
}

#[test]
fn x11_explicit_unicode_preserves_ordinary_command_keysyms() {
    for (sym, command) in [
        (0xff08, Key::Backspace),
        (0xff09, Key::Tab),
        (0xff0d, Key::Enter),
        (0xff51, Key::Left),
        (0xffc9, Key::DeveloperTools),
    ] {
        assert_eq!(translate_keysym(sym), Some(command));
        let text = Key::Character(char::from_u32(sym).unwrap());
        assert_eq!(translate_keysym(0x01000000 | sym), Some(text));
    }
    assert_eq!(translate_keysym(0x0101f642), Some(Key::Character('🙂')));
    for sym in [0xff21, 0x01000008, 0x0100d800, 0x01110000] {
        assert_eq!(translate_keysym(sym), None);
    }
}

fn check_editor(app: &mut Browser) {
    // These scalars overlap Backspace, Tab, Left and End, followed by
    // two supplementary characters and a real Backspace.
    for ch in "a（）ｑｗ🙂𐐷b".chars() {
        app.handle_key(Key::Character(ch), false, false, false);
    }
    app.handle_key(Key::Backspace, false, false, false);
    app.handle_key(Key::Character('a'), true, false, false);
    assert_eq!(app.copy_selection().as_deref(), Some("a（）ｑｗ🙂𐐷"));
}

#[test]
fn explicit_characters_edit_the_address_without_invoking_commands() {
    let mut app = browser();
    app.handle_key(Key::Character('l'), true, false, false);
    check_editor(&mut app);
    assert_eq!(app.document().title, "History");
}

#[test]
fn explicit_characters_edit_the_console_and_its_filter() {
    let mut app = browser();
    app.handle_key(Key::Character('j'), true, true, false);
    check_editor(&mut app);
    app.handle_key(Key::Character('f'), true, false, false);
    check_editor(&mut app);
}

#[test]
fn a_missing_shift_symbol_never_uses_the_next_key() {
    use mg_browser::platform::translate_keycode;
    use x11rb::protocol::xproto::GetKeyboardMappingReply;

    let mut map = GetKeyboardMappingReply {
        keysyms_per_keycode: 1,
        keysyms: vec![97, 0xff0d],
        ..Default::default()
    };
    assert_eq!(
        translate_keycode(&map, 8, 8, true),
        Some(Key::Character('a'))
    );
    assert_eq!(translate_keycode(&map, 8, 9, false), Some(Key::Enter));
    assert_eq!(translate_keycode(&map, 8, 7, false), None);
    assert_eq!(translate_keycode(&map, 8, 10, false), None);
    map.keysyms_per_keycode = 2;
    map.keysyms = vec![97, 0, 98, 66];
    assert_eq!(
        translate_keycode(&map, 8, 8, true),
        Some(Key::Character('a'))
    );
    assert_eq!(
        translate_keycode(&map, 8, 9, true),
        Some(Key::Character('B'))
    );
    map.keysyms_per_keycode = 0;
    assert_eq!(translate_keycode(&map, 8, 8, true), None);
}

#[test]
fn dead_keys_and_iso_modifiers_do_not_insert_unicode() {
    // ISO level switches, dead accents, accessibility and virtual screen keys.
    for sym in [
        0xfe03, 0xfe02, 0xfe50, 0xfe51, 0xfe53, 0xfe62, 0xfe70, 0xfed1,
    ] {
        assert_eq!(translate_keysym(sym), None);
        let text = Key::Character(char::from_u32(sym).unwrap());
        assert_eq!(translate_keysym(0x01000000 | sym), Some(text));
    }
    assert_eq!(translate_keysym(0xfe20), Some(Key::Tab));
    assert_eq!(
        translate_keysym(0x0100fe20),
        Some(Key::Character('\u{fe20}'))
    );
}
