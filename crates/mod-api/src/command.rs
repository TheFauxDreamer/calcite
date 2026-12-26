//! Brigadier-style commands: `literal("home").then(argument("name", ArgType::Word).executes(...))`.
//!
//! The server adds these nodes after vanilla's, checks arguments with vanilla's parsers and sends them to clients in the
//! command tree, so vanilla clients complete and color them like any other command.

use crate::Ctx;
use crate::text::Text;
use crate::types::{BlockPos, LevelId, PlayerId};

/// What an argument parses, named after the vanilla argument type it uses.
#[derive(Debug, Clone, PartialEq)]
pub enum ArgType {
    /// `minecraft:bool`
    Bool,
    /// `minecraft:integer`
    Integer { min: Option<i32>, max: Option<i32> },
    /// `minecraft:double`
    Double { min: Option<f64>, max: Option<f64> },
    /// `minecraft:word`: letters, digits and `_-.+`.
    Word,
    /// `minecraft:quoted_string`: a word, or anything in quotes.
    QuotedString,
    /// `minecraft:greedy_string`: the rest of the line. Only valid as the last argument.
    GreedyString,
    /// `minecraft:entity` limited to one player: a name or a selector such as `@p`.
    Player,
    /// `minecraft:entity` limited to players: a name or a selector such as `@a`.
    Players,
    /// `minecraft:block_pos`: `x y z`, with `~` and `^`.
    BlockPos,
    /// `minecraft:vec3`
    Vec3,
    /// `minecraft:column_pos`: `x z`, with `~` and `^`; the value is a `BlockPos` with y 0.
    ColumnPos,
    /// `minecraft:message`: the rest of the line, where operators may use selectors.
    Message,
    /// `minecraft:dimension`: an identifier, such as `minecraft:the_nether`. As with `DimensionArgument`, whether such a
    /// level exists is for the mod to check.
    Dimension,
    /// `minecraft:uuid`: a UUID in its usual hyphenated form.
    Uuid,
    /// `minecraft:game_profile`: a player by name, in the game or not, or a selector for players. The value is `Players`.
    GameProfile,
    /// `minecraft:time`: a number of ticks, or of days, seconds or ticks with `d`, `s` or `t`. The value is `Integer`.
    Time { min: i32 },
}

/// What a client asks to complete at an argument with its own suggestions (`SuggestionsBuilder`).
#[derive(Debug, Clone, PartialEq)]
pub struct SuggestionRequest {
    /// The command line, without the slash, up to the cursor.
    pub input: String,
    /// Where the argument being completed starts in `input`.
    pub start: usize,
    /// The dimensions the server has, in its order.
    pub levels: Vec<LevelId>,
    /// The players in the game, in the order they joined.
    pub players: Vec<String>,
}

/// The completions for a request: where they start in the input (`SuggestionsBuilder.createOffset`) and the texts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Suggested {
    pub start: usize,
    pub texts: Vec<String>,
}

/// A node's own suggestions, as `.suggests(provider)` gives them: clients ask the server (`minecraft:ask_server`).
#[derive(Clone)]
pub struct SuggestionProvider(pub std::sync::Arc<dyn Fn(&SuggestionRequest) -> Suggested + Send + Sync>);

impl std::fmt::Debug for SuggestionProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SuggestionProvider")
    }
}

impl PartialEq for SuggestionProvider {
    fn eq(&self, other: &SuggestionProvider) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Who may see and run a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requirement {
    /// An operator level from 0 to 4, as vanilla's own commands use.
    Level(u8),
    /// A permission node from `permissions.toml`, falling back to an operator level, as `Permissions.require` does.
    Permission { node: String, default_level: u8 },
}

pub(crate) type Executor<M> = Box<dyn FnMut(&mut M, &mut Ctx<'_, M>, &mut CommandContext) -> CommandResult + Send>;

/// A node of a command under construction.
pub struct Node<M> {
    pub(crate) name: String,
    pub(crate) argument: Option<ArgType>,
    pub(crate) requirement: Option<Requirement>,
    pub(crate) executor: Option<Executor<M>>,
    pub(crate) suggests: Option<SuggestionProvider>,
    pub(crate) children: Vec<Node<M>>,
}

/// A fixed word, such as the command's name.
pub fn literal<M>(name: impl Into<String>) -> Node<M> {
    Node { name: name.into(), argument: None, requirement: None, executor: None, suggests: None, children: Vec::new() }
}

/// A value the player types.
pub fn argument<M>(name: impl Into<String>, kind: ArgType) -> Node<M> {
    Node { name: name.into(), argument: Some(kind), requirement: None, executor: None, suggests: None, children: Vec::new() }
}

impl<M> Node<M> {
    pub fn then(mut self, child: Node<M>) -> Node<M> {
        self.children.push(child);
        self
    }

    /// Adds a fixed word under this node and builds it with `build`. The same as `.then(literal(name))`, but closures
    /// inside `build` know the mod's type without annotations.
    pub fn literal(self, name: impl Into<String>, build: impl FnOnce(Node<M>) -> Node<M>) -> Node<M> {
        self.then(build(literal(name)))
    }

    /// Adds an argument under this node and builds it with `build`, like [`Node::literal`].
    pub fn argument(self, name: impl Into<String>, kind: ArgType, build: impl FnOnce(Node<M>) -> Node<M>) -> Node<M> {
        self.then(build(argument(name, kind)))
    }

    /// Makes the command runnable when it ends at this node.
    pub fn executes(mut self, executor: impl FnMut(&mut M, &mut Ctx<'_, M>, &mut CommandContext) -> CommandResult + Send + 'static) -> Node<M> {
        self.executor = Some(Box::new(executor));
        self
    }

    /// `.suggests(provider)` on an argument: completions the server works out, instead of the argument type's own.
    pub fn suggests(mut self, provider: impl Fn(&SuggestionRequest) -> Suggested + Send + Sync + 'static) -> Node<M> {
        self.suggests = Some(SuggestionProvider(std::sync::Arc::new(provider)));
        self
    }

    pub fn requires(mut self, requirement: Requirement) -> Node<M> {
        self.requirement = Some(requirement);
        self
    }

    /// `.requires(source -> source.hasPermissionLevel(level))`
    pub fn requires_level(self, level: u8) -> Node<M> {
        self.requires(Requirement::Level(level))
    }

    /// `.requires(Permissions.require(node, defaultLevel))`
    pub fn requires_permission(self, node: impl Into<String>, default_level: u8) -> Node<M> {
        self.requires(Requirement::Permission { node: node.into(), default_level })
    }
}

/// A command node as data, which the server builds its tree from. `handler` indexes the mod's executors.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandSpec {
    pub name: String,
    pub argument: Option<ArgType>,
    pub requirement: Option<Requirement>,
    pub handler: Option<usize>,
    pub suggests: Option<SuggestionProvider>,
    pub children: Vec<CommandSpec>,
}

pub(crate) fn split<M>(node: Node<M>, executors: &mut Vec<Executor<M>>) -> CommandSpec {
    let handler = node.executor.map(|executor| {
        executors.push(executor);
        executors.len() - 1
    });
    CommandSpec {
        name: node.name,
        argument: node.argument,
        requirement: node.requirement,
        handler,
        suggests: node.suggests,
        children: node.children.into_iter().map(|child| split(child, executors)).collect(),
    }
}

/// Who ran a command and from where: Brigadier's `ServerCommandSource`.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandSource {
    /// Set when a player ran it, directly or through `/execute as`.
    pub player: Option<PlayerId>,
    pub name: String,
    pub level: LevelId,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub op_level: u8,
}

/// An argument after the server resolved it: selectors become players, relative coordinates become positions.
#[derive(Debug, Clone, PartialEq)]
pub enum ArgValue {
    Bool(bool),
    Integer(i32),
    Double(f64),
    String(String),
    Players(Vec<PlayerId>),
    BlockPos(BlockPos),
    Vec3([f64; 3]),
    Message(Text),
    Uuid(u128),
}

/// The command being run: its source, its arguments and the feedback to send back.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandContext {
    pub source: CommandSource,
    /// The command line, without the slash.
    pub input: String,
    arguments: Vec<(String, ArgValue)>,
    feedback: Vec<(Text, bool)>,
    failures: Vec<Text>,
}

/// `Command.SINGLE_SUCCESS` and friends: the result count, or the error shown in red.
pub type CommandResult = Result<i32, CommandError>;

/// A failed command. The text goes back to the source in red, like vanilla's errors.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandError(pub Text);

impl CommandError {
    pub fn new(text: impl Into<Text>) -> CommandError {
        CommandError(text.into())
    }
}

impl<T: Into<Text>> From<T> for CommandError {
    fn from(text: T) -> CommandError {
        CommandError(text.into())
    }
}

impl CommandContext {
    pub fn new(source: CommandSource, input: String, arguments: Vec<(String, ArgValue)>) -> CommandContext {
        CommandContext { source, input, arguments, feedback: Vec::new(), failures: Vec::new() }
    }

    pub fn argument(&self, name: &str) -> Option<&ArgValue> {
        self.arguments.iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    pub fn string(&self, name: &str) -> Result<&str, CommandError> {
        match self.argument(name) {
            Some(ArgValue::String(text)) => Ok(text),
            _ => Err(missing(name)),
        }
    }

    pub fn integer(&self, name: &str) -> Result<i32, CommandError> {
        match self.argument(name) {
            Some(ArgValue::Integer(value)) => Ok(*value),
            _ => Err(missing(name)),
        }
    }

    pub fn double(&self, name: &str) -> Result<f64, CommandError> {
        match self.argument(name) {
            Some(ArgValue::Double(value)) => Ok(*value),
            _ => Err(missing(name)),
        }
    }

    pub fn boolean(&self, name: &str) -> Result<bool, CommandError> {
        match self.argument(name) {
            Some(ArgValue::Bool(value)) => Ok(*value),
            _ => Err(missing(name)),
        }
    }

    /// The one player an [`ArgType::Player`] argument named.
    pub fn player(&self, name: &str) -> Result<PlayerId, CommandError> {
        match self.argument(name) {
            Some(ArgValue::Players(players)) if players.len() == 1 => Ok(players[0]),
            _ => Err(missing(name)),
        }
    }

    pub fn players(&self, name: &str) -> Result<&[PlayerId], CommandError> {
        match self.argument(name) {
            Some(ArgValue::Players(players)) => Ok(players),
            _ => Err(missing(name)),
        }
    }

    pub fn block_pos(&self, name: &str) -> Result<BlockPos, CommandError> {
        match self.argument(name) {
            Some(ArgValue::BlockPos(pos)) => Ok(*pos),
            _ => Err(missing(name)),
        }
    }

    pub fn vec3(&self, name: &str) -> Result<[f64; 3], CommandError> {
        match self.argument(name) {
            Some(ArgValue::Vec3(position)) => Ok(*position),
            _ => Err(missing(name)),
        }
    }

    pub fn message(&self, name: &str) -> Result<&Text, CommandError> {
        match self.argument(name) {
            Some(ArgValue::Message(text)) => Ok(text),
            _ => Err(missing(name)),
        }
    }

    pub fn uuid(&self, name: &str) -> Result<u128, CommandError> {
        match self.argument(name) {
            Some(ArgValue::Uuid(uuid)) => Ok(*uuid),
            _ => Err(missing(name)),
        }
    }

    /// `source.sendFailure(text)`: a line back in red, while the command goes on, unlike an error.
    pub fn fail(&mut self, text: impl Into<Text>) {
        self.failures.push(text.into());
    }

    /// The failures sent so far; the server sends them as the command runs, before its feedback.
    pub fn take_failures(&mut self) -> Vec<Text> {
        std::mem::take(&mut self.failures)
    }

    /// The player who ran the command, or vanilla's "A player is required" error: `source.getPlayerOrThrow()`.
    pub fn player_source(&self) -> Result<PlayerId, CommandError> {
        self.source.player.ok_or_else(|| CommandError(Text::translatable("permissions.requires.player", Vec::new())))
    }

    /// `source.sendFeedback(text, false)`: a line back to whoever ran the command.
    pub fn reply(&mut self, text: impl Into<Text>) {
        self.feedback.push((text.into(), false));
    }

    /// `source.sendFeedback(text, true)`: also tells other operators, as admin commands do.
    pub fn reply_to_ops(&mut self, text: impl Into<Text>) {
        self.feedback.push((text.into(), true));
    }

    /// The feedback so far, with whether each line goes to operators too. The server sends it after the command ran.
    pub fn take_feedback(&mut self) -> Vec<(Text, bool)> {
        std::mem::take(&mut self.feedback)
    }
}

fn missing(name: &str) -> CommandError {
    CommandError(Text::literal(format!("No such argument '{name}' exists on this command")))
}
