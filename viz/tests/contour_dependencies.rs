use viz_lang_compiler::{Body, Program, parse_expression, stdlib, verify};

#[test]
fn editing_isoline_helpers_invalidates_only_the_matching_definition() {
    const FRACTION: &str = "isoline_fraction";
    const DETERMINANT: &str = "isoline_determinant";
    const UNRELATED: &str = "thermal_plume";
    let mut program = Program::new();
    for name in [FRACTION, DETERMINANT, UNRELATED] {
        program.extend(stdlib::linked("geometry", name).unwrap());
    }
    let original = verify(&program).unwrap().facts;
    for (symbol, replacement) in [
        (
            FRACTION,
            "if level == a {0.0} else if level == b {1.0} else {0.5 * ((level - a) / (b - a))}",
        ),
        (
            DETERMINANT,
            "(b - level) * (d - level) - (a - level) * (c - level)",
        ),
    ] {
        let mut edited = program.clone();
        edited.get_mut(symbol).unwrap().body = Body::Fn(parse_expression(replacement).unwrap());
        let updated = verify(&edited).unwrap().facts;
        assert_eq!(updated.len(), original.len());
        let invalidated: Vec<_> = original
            .iter()
            .filter(|(name, fact)| updated[*name].id != fact.id)
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(invalidated, [symbol]);
        assert_eq!(updated[UNRELATED].id, original[UNRELATED].id);
    }
}
