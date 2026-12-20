//! Greets each player who joins, and counts their visits in the world's save.
//!
//! The Fabric version of this would register `ServerPlayConnectionEvents.JOIN` and keep the counts in a `PersistentState`.

use std::collections::BTreeMap;

use calcite_mod_api::{Color, Ctx, Mod, PlayerId, PlayerInfo, Registrar, Text};

#[derive(Default)]
pub struct Welcome {
    visits: BTreeMap<PlayerId, u32>,
}

impl Mod for Welcome {
    fn id(&self) -> &'static str {
        "welcome"
    }

    fn init(&mut self, registrar: &mut Registrar<Welcome>) {
        registrar.saved_data(|welcome| &mut welcome.visits);
        registrar.on_join(Welcome::greet);
    }
}

impl Welcome {
    fn greet(&mut self, ctx: &mut Ctx<'_, Welcome>, player: &PlayerInfo) {
        let visits = self.visits.entry(player.id).or_default();
        *visits += 1;
        ctx.send_message(player.id, &greeting(&player.name, *visits));
    }
}

pub fn greeting(name: &str, visits: u32) -> Text {
    let line = if visits == 1 { format!("Welcome, {name}!") } else { format!("Welcome back, {name}! Visit number {visits}.") };
    Text::literal(line).color(Color::Gold)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_visits_get_a_plain_welcome() {
        assert_eq!(greeting("Alex", 1).plain(), "Welcome, Alex!");
        assert_eq!(greeting("Alex", 3).plain(), "Welcome back, Alex! Visit number 3.");
    }
}
