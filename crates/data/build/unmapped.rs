use std::collections::BTreeSet;
use std::sync::Mutex;

static UNMAPPED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static STOOD_IN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

pub fn mapped<'a>(rules: &[(&str, &'a str)], hook: &str, class: &str) -> &'a str {
    match rules.iter().find(|(name, _)| *name == class) {
        Some((_, rule)) => rule,
        None if let Some(rule) = crate::modded::rule(hook, class) => rule,
        None if let Some(stand_in) = crate::modded::pending(hook, class)
            && let Some((_, rule)) = rules.iter().find(|(name, _)| *name == stand_in) =>
        {
            stood_in(hook, class);
            rule
        }
        None => {
            note(hook, class);
            "Unmapped"
        }
    }
}

/// Records that a class of a mod still being ported does what a vanilla class does.
pub fn stood_in(hook: &str, class: &str) {
    STOOD_IN.lock().expect("the pending list is never poisoned").insert(format!("{hook} from {class}"));
}

pub fn note(hook: &str, class: &str) {
    UNMAPPED.lock().expect("the unmapped list is never poisoned").insert(format!("{hook} from {class}"));
}

pub fn check() {
    let stood_in = STOOD_IN.lock().expect("the pending list is never poisoned");
    if !stood_in.is_empty() {
        let lines: Vec<&str> = stood_in.iter().map(String::as_str).collect();
        println!("cargo::warning={} hooks are not ported yet and do what vanilla does: {}", lines.len(), lines.join(", "));
    }
    let unmapped = UNMAPPED.lock().expect("the unmapped list is never poisoned");
    let lines: Vec<&str> = unmapped.iter().map(String::as_str).collect();
    assert!(lines.is_empty(), "these hooks come from classes no rule maps, so their behaviour is not ported:\n{}", lines.join("\n"));
}
