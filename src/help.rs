//! The help text, read from `docs/HELP.md`: topics made of a few kinds of
//! block.

pub const TEXT: &str = include_str!("../docs/HELP.md");

#[derive(Debug, PartialEq)]
pub enum Block {
    Heading(String),
    Words(String),
    /// A step or a point, with what stands before it.
    Item(String, String),
    /// The first row holds the column names.
    Table(Vec<Vec<String>>),
}

impl Block {
    /// What the block says, without the marks for bold and keys.
    fn plain(&self) -> String {
        let text = match self {
            Self::Heading(t) | Self::Words(t) | Self::Item(_, t) => t.clone(),
            Self::Table(rows) => rows.concat().join(" "),
        };
        text.replace(['*', '`'], "")
    }
}

#[derive(Debug, PartialEq)]
pub struct Topic {
    pub title: String,
    pub blocks: Vec<Block>,
}

impl Topic {
    /// Whether every one of the words stands somewhere in the topic.
    pub fn has(&self, words: &str) -> bool {
        let mut all = self.title.clone();
        for block in &self.blocks {
            all.push(' ');
            all.push_str(&block.plain());
        }
        let all = all.to_lowercase();
        let words = words.to_lowercase();
        words.split_whitespace().all(|word| all.contains(word))
    }
}

fn item(line: &str) -> Option<(String, String)> {
    if let Some(rest) = line.strip_prefix("- ") {
        return Some(("•".into(), rest.into()));
    }
    let (number, rest) = line.split_once(". ")?;
    let counted = !number.is_empty() && number.parse::<u32>().is_ok();
    counted.then(|| (format!("{number}."), rest.into()))
}

fn row(line: &str) -> Option<Vec<String>> {
    let inner = line.strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(|cell| cell.trim().into()).collect())
}

fn add_row(blocks: &mut Vec<Block>, cells: Vec<String>, fresh: bool) {
    if cells.iter().all(|cell| cell.chars().all(|c| c == '-')) {
        return;
    }
    match blocks.last_mut() {
        Some(Block::Table(rows)) if !fresh => rows.push(cells),
        _ => blocks.push(Block::Table(vec![cells])),
    }
}

/// A line under a point or a paragraph carries it on.
fn add_words(blocks: &mut Vec<Block>, line: &str, fresh: bool) {
    match blocks.last_mut() {
        Some(Block::Words(text) | Block::Item(_, text)) if !fresh => {
            text.push(' ');
            text.push_str(line.trim());
        }
        _ => blocks.push(Block::Words(line.trim().into())),
    }
}

fn add(blocks: &mut Vec<Block>, line: &str, fresh: bool) {
    if let Some(cells) = row(line) {
        add_row(blocks, cells, fresh);
    } else if let Some(title) = line.strip_prefix("### ") {
        blocks.push(Block::Heading(title.into()));
    } else if let Some((mark, text)) = item(line) {
        blocks.push(Block::Item(mark, text));
    } else {
        add_words(blocks, line, fresh);
    }
}

pub fn topics(text: &str) -> Vec<Topic> {
    let mut topics: Vec<Topic> = Vec::new();
    let mut fresh = true;
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            let title = title.into();
            topics.push(Topic {
                title,
                blocks: Vec::new(),
            });
            fresh = true;
        } else if line.trim().is_empty() {
            fresh = true;
        } else if let Some(topic) = topics.last_mut() {
            add(&mut topic.blocks, line, fresh);
            fresh = false;
        }
    }
    topics
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Style {
    Plain,
    Bold,
    Key,
}

/// A line cut into plain, bold (`**`) and key (`` ` ``) pieces.
pub fn pieces(line: &str) -> Vec<(Style, &str)> {
    let mut found = Vec::new();
    for (i, part) in line.split('`').enumerate() {
        if i % 2 == 1 {
            found.push((Style::Key, part));
            continue;
        }
        for (j, words) in part.split("**").enumerate() {
            let bold = j % 2 == 1;
            let style = if bold { Style::Bold } else { Style::Plain };
            found.push((style, words));
        }
    }
    found.retain(|piece| !piece.1.is_empty());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_read_as_topics() {
        let all = topics(TEXT);
        assert_eq!(all[0].title, "Start here");
        assert_eq!(all.last().unwrap().title, "All keys");
        let blocks = all[0].blocks.iter();
        let steps = blocks.filter(|b| matches!(b, Block::Item(..))).count();
        assert_eq!(steps, 4);
        assert!(all[0].has("magnet CTRL+L"));
        assert!(!all[0].has("firefox"));
    }

    #[test]
    fn bold_and_keys_are_told_apart() {
        let cut = pieces("Press **Pause** or `Space`.");
        let want = [
            (Style::Plain, "Press "),
            (Style::Bold, "Pause"),
            (Style::Plain, " or "),
            (Style::Key, "Space"),
            (Style::Plain, "."),
        ];
        assert_eq!(cut, want);
    }
}
