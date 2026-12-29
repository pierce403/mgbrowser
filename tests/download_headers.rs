//! Response header names are parsed before the ordinary download sanitizer.
use mg_chassis::downloads::{
    parse_content_disposition, sanitize_download_filename, should_download_response,
};

#[test]
fn quoted_delimiters_are_data_even_in_other_parameters() {
    for (header, name) in [
        (r#"attachment; filename="Q1; Q2.csv""#, "Q1; Q2.csv"),
        (
            r#"attachment; filename="Q1\"; Q2.csv"; size=8"#,
            "Q1\"; Q2.csv",
        ),
        (
            r#"attachment; filename="one\\two;three.csv""#,
            "one\\two;three.csv",
        ),
        (
            r#"attachment; title="text; filename*=UTF-8''extra.pdf"; filename=report.pdf"#,
            "report.pdf",
        ),
        (
            r#"attachment; filename="a; filename=b.txt""#,
            "a; filename=b.txt",
        ),
        (
            r#"attachment; title="one\\"; filename="two;three.csv""#,
            "two;three.csv",
        ),
    ] {
        assert_eq!(
            parse_content_disposition(header),
            (true, Some(name.to_owned())),
            "{header}"
        );
        assert!(should_download_response("text/plain", Some(header)));
    }
    let inline = r#"inline; filename="one; two.jpg""#;
    assert_eq!(
        parse_content_disposition(inline),
        (false, Some("one; two.jpg".into()))
    );
    assert!(!should_download_response("text/plain", Some(inline)));
}

#[test]
fn extended_names_use_utf8_and_drop_the_language_tag_in_either_order() {
    for fields in [
        "filename=fallback.txt; FILENAME*=UTF-8'fr'caf%C3%A9%3B+A.txt",
        "filename*=utf-8'en-US'caf%c3%a9%3b+A.txt; filename=fallback.txt",
        "filename*=UTF-8''caf%C3%A9%3B+A.txt",
    ] {
        assert_eq!(
            parse_content_disposition(&format!(" Attachment ; {fields}")),
            (true, Some("café;+A.txt".into()))
        );
    }
    let (_, name) =
        parse_content_disposition("attachment; filename*=UTF-8'en'%2Fdocs%2Fnotes%3B%20v2%3F.txt");
    assert_eq!(
        sanitize_download_filename(name.as_deref(), "https://example.test/f", "text/plain"),
        "notes; v2_.txt"
    );
}

#[test]
fn invalid_extensions_keep_the_ordinary_filename() {
    for value in [
        "unknown''caf%E9",
        "utf-8''%FF",
        "UTF-8''bad%0",
        "UTF-8''a%2g",
        "UTF-8''",
        "utf-8''%20",
        "txt",
        "utf-8'en",
        "UTF-8''bad file",
        "UTF-8''bad*",
    ] {
        let header = format!("attachment; filename=normal.txt; filename*={value}");
        assert_eq!(
            parse_content_disposition(&header),
            (true, Some("normal.txt".into())),
            "{value}"
        );
    }
    assert_eq!(
        parse_content_disposition(r#"attachment; filename="unfinished; size=17"#),
        (true, None)
    );
}

#[test]
fn unescaped_utf8_parameter_characters_are_limited_to_the_attribute_alphabet() {
    for byte in 0x20u8..=0x7e {
        let name = format!("a{}z", char::from(byte));
        let header = format!("attachment; filename=normal.txt; filename*=utf-8''{name}");
        let allowed = byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte);
        let expected = if allowed {
            name.as_str()
        } else if byte == b';' {
            "a"
        } else {
            "normal.txt"
        };
        assert_eq!(
            parse_content_disposition(&header).1.as_deref(),
            Some(expected),
            "{name}"
        );
    }
}

#[test]
fn quoted_pairs_decode_once_and_require_a_closing_quote() {
    for (header, expected) in [
        (
            r#"attachment; filename="one\;two.txt""#,
            Some("one;two.txt"),
        ),
        (r#"attachment; filename="a\ b.txt""#, Some("a b.txt")),
        (r#"attachment; filename="a\\\"b.txt""#, Some("a\\\"b.txt")),
        (r#"attachment; filename="a\""#, None),
        (r#"attachment; filename="a"b""#, None),
        (r#"attachment; filename="a" trailing"#, None),
    ] {
        assert_eq!(
            parse_content_disposition(header).1.as_deref(),
            expected,
            "{header}"
        );
    }
    let (_, name) = parse_content_disposition(r#"attachment; filename="C:\\docs\\read; me.txt""#);
    assert_eq!(
        sanitize_download_filename(name.as_deref(), "https://example.test/f", "text/plain"),
        "read; me.txt"
    );
}

#[test]
fn legacy_latin1_names_preserve_ascii_and_decode_non_utf8_bytes() {
    for (fields, name) in [
        ("filename*=ISO-8859-1''Q1%20report.pdf", "Q1 report.pdf"),
        (
            "filename=plain.txt; filename*=iso-8859-1'fr'caf%E9.txt",
            "café.txt",
        ),
        (
            "filename*=Latin1'de'Gr%FC%DFe.txt; filename=fallback.txt",
            "Grüße.txt",
        ),
        (
            "filename=plain.txt; filename*=iso-8859-1''bad%0",
            "plain.txt",
        ),
    ] {
        assert_eq!(
            parse_content_disposition(&format!("attachment; {fields}")),
            (true, Some(name.to_owned())),
            "{fields}"
        );
    }
}
