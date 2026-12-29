use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

use super::clock;
use super::join::{Session, Transcript, compare_transcripts, join, join_scattered};
use super::login::Target;
use super::tape::on_vanilla;

pub type Script = fn(&mut Session);

const GAP: Duration = Duration::from_secs(2);

pub fn compare_scenarios(
    vanilla: Target,
    ours: Target,
    group: &str,
    scenarios: &[(&str, Script)],
) -> Vec<String> {
    compare_joined(vanilla, ours, group, scenarios, join)
}

pub fn compare_scattered_scenarios(vanilla: Target, ours: Target, group: &str, scenarios: &[(&str, Script)]) -> Vec<String> {
    compare_joined(vanilla, ours, group, scenarios, join_scattered)
}

fn compare_joined(
    vanilla: Target,
    ours: Target,
    group: &str,
    scenarios: &[(&str, Script)],
    joining: fn(Target, &str) -> Session,
) -> Vec<String> {
    let given_up = Arc::new(AtomicBool::new(false));
    let play_all = |target: Target| -> Vec<Transcript> {
        let mut transcripts = Vec::new();
        for (index, &(name, script)) in scenarios.iter().enumerate() {
            if index > 0 {
                clock::rest(target.0, GAP);
            }
            transcripts.push(play(target, name, script, joining, &given_up));
        }
        transcripts
    };
    let (vanilla, ours) = thread::scope(|scope| {
        let vanilla = scope.spawn(|| on_vanilla(vanilla.0, &format!("scenarios {group}"), || play_all(vanilla)));
        let ours = play_all(ours);
        (vanilla.join().expect("vanilla sessions"), ours)
    });
    scenarios
        .iter()
        .zip(vanilla.iter().zip(&ours))
        .flat_map(|(&(name, _), (vanilla, ours))| compare_transcripts(&format!("{group} {name}"), vanilla, ours))
        .collect()
}

fn play(target: Target, name: &str, script: Script, joining: fn(Target, &str) -> Session, given_up: &Arc<AtomicBool>) -> Transcript {
    let mut session = joining(target, name);
    // Without this the other side would play its whole script against nothing.
    session.must_have_joined(target.0, given_up);
    script(&mut session);
    session.transcript
}
