use calcite_nbt::{Compound, Tag};

const TEXT: &str = "text";
const EXTRA: &str = "extra";

pub struct Text {
    fields: Vec<(&'static str, Tag)>,
    siblings: Vec<Tag>,
}

impl Text {
    pub fn literal(text: &str) -> Text {
        Text {
            fields: vec![(TEXT, Tag::String(text.to_owned()))],
            siblings: Vec::new(),
        }
    }

    pub fn empty() -> Text {
        Text::literal("")
    }

    pub fn translatable(key: &str, args: Vec<Tag>) -> Text {
        let mut fields = vec![("translate", Tag::String(key.to_owned()))];
        if !args.is_empty() {
            fields.push(("with", Tag::List(args)));
        }
        Text {
            fields,
            siblings: Vec::new(),
        }
    }

    fn with(mut self, key: &'static str, value: Tag) -> Text {
        match self.fields.iter_mut().find(|(name, _)| *name == key) {
            Some((_, slot)) => *slot = value,
            None => self.fields.push((key, value)),
        }
        self
    }

    pub fn color(self, color: &str) -> Text {
        self.with("color", Tag::String(color.to_owned()))
    }

    pub fn italic(self) -> Text {
        self.with("italic", Tag::Byte(1))
    }

    pub fn bold(self) -> Text {
        self.with("bold", Tag::Byte(1))
    }

    pub fn underlined(self) -> Text {
        self.with("underlined", Tag::Byte(1))
    }

    pub fn font(self, font: &str) -> Text {
        self.with("font", Tag::String(font.to_owned()))
    }

    pub fn suggest_command(self, command: &str) -> Text {
        let event = compound(vec![
            ("action", Tag::String("suggest_command".to_owned())),
            ("command", Tag::String(command.to_owned())),
        ]);
        self.with("click_event", event)
    }

    pub fn open_url(self, url: &str) -> Text {
        let event = compound(vec![
            ("action", Tag::String("open_url".to_owned())),
            ("url", Tag::String(url.to_owned())),
        ]);
        self.with("click_event", event)
    }

    pub fn copy_to_clipboard(self, value: &str) -> Text {
        let event = compound(vec![
            ("action", Tag::String("copy_to_clipboard".to_owned())),
            ("value", Tag::String(value.to_owned())),
        ]);
        self.with("click_event", event)
    }

    pub fn hover_text(self, text: Tag) -> Text {
        let event = compound(vec![("action", Tag::String("show_text".to_owned())), ("value", text)]);
        self.with("hover_event", event)
    }

    pub fn hover_event(self, event: Tag) -> Text {
        self.with("hover_event", event)
    }

    pub fn insertion(self, text: &str) -> Text {
        self.with("insertion", Tag::String(text.to_owned()))
    }

    pub fn append(mut self, sibling: Tag) -> Text {
        self.siblings.push(sibling);
        self
    }

    pub fn into_tag(self) -> Tag {
        let plain = self.siblings.is_empty() && self.fields.len() == 1 && self.fields[0].0 == TEXT;
        let mut fields = self.fields;
        if plain {
            return fields.pop().expect("a literal has its text").1;
        }
        if !self.siblings.is_empty() {
            fields.push((EXTRA, Tag::List(self.siblings)));
        }
        compound(fields)
    }
}

pub fn copy_on_click(text: &str) -> Tag {
    let copied = Text::literal(text)
        .color("green")
        .copy_to_clipboard(text)
        .hover_text(Text::translatable("chat.copy.click", Vec::new()).into_tag())
        .insertion(text)
        .into_tag();
    Text::translatable("chat.square_brackets", vec![copied]).into_tag()
}

pub fn compound(entries: Vec<(&str, Tag)>) -> Tag {
    let mut compound = Compound::new();
    for (key, value) in entries {
        compound.insert(key.to_owned(), value);
    }
    Tag::Compound(compound.into_java_order())
}
