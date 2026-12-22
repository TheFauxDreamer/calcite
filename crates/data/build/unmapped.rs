use std::collections::BTreeSet;
use std::sync::Mutex;

static UNMAPPED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

pub fn mapped<'a>(rules: &[(&str, &'a str)], hook: &str, class: &str) -> &'a str {
    match rules.iter().find(|(name, _)| *name == class) {
        Some((_, rule)) => rule,
        None if let Some(rule) = crate::modded::rule(hook, class) => rule,
        None => {
            note(hook, class);
            "Unmapped"
        }
    }
}

pub fn note(hook: &str, class: &str) {
    UNMAPPED.lock().expect("the unmapped list is never poisoned").insert(format!("{hook} from {class}"));
}

pub fn check() {
    let unmapped = UNMAPPED.lock().expect("the unmapped list is never poisoned");
    let lines: Vec<&str> = unmapped.iter().map(String::as_str).collect();
    assert!(lines.is_empty(), "these hooks come from classes no rule maps, so their behaviour is not ported:\n{}", lines.join("\n"));
}
