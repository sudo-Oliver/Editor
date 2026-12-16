//! The protocol between the editor and an add-on.
//!
//! An add-on is a program of its own. It reads one JSON message per line from
//! stdin and writes one per line to stdout. It describes its panel as a tree of
//! nodes, which the editor draws. When stdin closes, the add-on should exit.

use serde::{Deserialize, Serialize};

pub const API_VERSION: u32 = 2;
/// The oldest version the editor still runs. Messages that came later only go
/// to add-ons that declare a version that has them.
pub const OLDEST_API_VERSION: u32 = 1;

/// What this editor can do beyond `API_VERSION`, sent with `HostMessage::Init`.
/// Add-ons check these rather than the version, so that they work on an
/// editor that lacks one by doing without it.
pub const FEATURES: &[&str] = &[
    "markdown", "tree_edits", "notify", "events", "pdf", "bib", "insert", "files", "review", "outline", "status", "commands", "drag", "documents", "selection", "synctex", "fixes", "build_control", "git", "packages", "references", "word_count", "pdf_search", "edit_groups", "more_events", "external_access", "bib_write", "cite_query", "bib_sync", "new_file_menu", "cite_info", "open_pdf", "cite_marks", "open_url", "file_banner", "data_dir", "source_text",
];

/// What an add-on may ask the editor for. Add-ons are not sandboxed, so this
/// limits the requests below and not the program itself.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ReadProject,
    EditDocuments,
    Compile,
    Secrets,
    Citations,
    LookupDoi,
    /// Says that the add-on passes what it may do on to programs outside the
    /// editor, such as Claude through a connector. It allows no request by
    /// itself; the user sees it before turning the add-on on.
    ExternalAccess,
}

impl Permission {
    pub fn description(self) -> &'static str {
        match self {
            Self::ReadProject => "Read project files",
            Self::EditDocuments => "Change documents",
            Self::Compile => "Save and compile",
            Self::Secrets => "Keep secrets in the system keychain",
            Self::Citations => "Offer citations",
            Self::LookupDoi => "Look up DOIs online",
            Self::ExternalAccess => "Lets programs outside the editor, such as Claude, use what this add-on can",
        }
    }
}

/// When the program of an add-on starts. Opening its panel and running one of
/// its commands always start it; these add more moments, so that an add-on
/// nobody needs costs nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Activation {
    /// When its panel first shows.
    Panel,
    /// As soon as a project is open.
    Project,
    /// As soon as a project that holds this file or folder is open, such as
    /// `.editor/zotero.json`: the add-on is needed there, and nowhere else.
    Contains(String),
    /// When one of its commands runs.
    Command,
    /// When a file whose name matches opens, such as `*.bib`.
    File(String),
    /// When a file of a language opens: `latex`, `bibtex` or `typst`.
    Language(String),
    /// When the citation picker opens.
    Citations,
}

impl Activation {
    pub fn parse(text: &str) -> Result<Self, String> {
        Ok(match text.split_once(':') {
            None if text == "panel" => Self::Panel,
            None if text == "project" => Self::Project,
            None if text == "command" => Self::Command,
            None if text == "citations" => Self::Citations,
            Some(("file", pattern)) if !pattern.is_empty() && !pattern.contains(['/', '\\']) => Self::File(pattern.to_string()),
            Some(("contains", path)) if !path.is_empty() && !path.starts_with(['/', '\\']) && !path.contains(':') && !path.split(['/', '\\']).any(|part| part == "..") => Self::Contains(path.to_string()),
            Some(("language", language)) if LANGUAGES.iter().any(|(name, _)| *name == language) => Self::Language(language.to_string()),
            _ => return Err(format!("\"{text}\" is not an activation. Use panel, project, command, citations, contains:<path in the project>, file:<pattern> or language:latex|bibtex|typst.")),
        })
    }

    /// Whether a file of this name starts the add-on.
    pub fn opens_with(&self, file_name: &str) -> bool {
        match self {
            Self::File(pattern) => matches_pattern(pattern, file_name),
            Self::Language(language) => {
                let extensions = LANGUAGES.iter().find(|(name, _)| name == language).map_or(&[][..], |(_, extensions)| *extensions);
                file_name.rsplit_once('.').is_some_and(|(_, extension)| extensions.iter().any(|known| known.eq_ignore_ascii_case(extension)))
            }
            _ => false,
        }
    }
}

const LANGUAGES: &[(&str, &[&str])] = &[("latex", &["tex", "ltx", "sty", "cls", "dtx"]), ("bibtex", &["bib"]), ("typst", &["typ"])];

/// `*` stands for any run of characters; letters match in any case.
pub fn matches_pattern(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.to_lowercase(), name.to_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

impl<'de> Deserialize<'de> for Activation {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::parse(&String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// `activation` takes one moment or a list of them.
fn activations<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Activation>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMore {
        One(Activation),
        More(Vec<Activation>),
    }
    Ok(match OneOrMore::deserialize(deserializer)? {
        OneOrMore::One(one) => vec![one],
        OneOrMore::More(more) => more,
    })
}

fn panel_only() -> Vec<Activation> {
    vec![Activation::Panel]
}

/// `addon.toml`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    #[serde(default)]
    pub description: String,
    pub api: u32,
    /// The oldest editor it runs on, written `>=0.2.0`.
    #[serde(default)]
    pub editor: Option<String>,
    #[serde(default = "panel_only", deserialize_with = "activations")]
    pub activation: Vec<Activation>,
    /// Relative to the folder of the add-on.
    pub program: String,
    /// An SVG file, relative to the folder of the add-on.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// Actions the user can run with keys or from menus. They exist only while
    /// the add-on is turned on, and running one starts it if needed.
    #[serde(default)]
    pub commands: Vec<AddonCommand>,
    /// Link schemes of its own program that `Request::OpenUrl` may open,
    /// such as `zotero`. `https` is always allowed.
    #[serde(default)]
    pub url_schemes: Vec<String>,
}

impl Manifest {
    pub fn activates(&self, moment: &Activation) -> bool {
        self.activation.contains(moment)
    }

    /// Whether opening a file of this name starts it.
    pub fn opens_with(&self, file_name: &str) -> bool {
        self.activation.iter().any(|activation| activation.opens_with(file_name))
    }

    /// The version after `>=` in `editor`, if any.
    pub fn oldest_editor(&self) -> Option<&str> {
        self.editor.as_deref().map(|range| range.trim().trim_start_matches(">=").trim())
    }
}

/// `[[commands]]` in `addon.toml`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AddonCommand {
    /// Unique within the add-on, a-z, 0-9, - and _.
    pub id: String,
    pub label: String,
    /// Default keys, written like `secondary-shift-k`. The user can change them
    /// in keymap.json under `addon.<add-on id>.<command id>`.
    #[serde(default)]
    pub keys: Vec<String>,
    /// Where else it shows: `editor` is the right-click menu of the editor.
    #[serde(default)]
    pub menus: Vec<CommandMenu>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandMenu {
    Editor,
    /// Under "New file" in the file tree and the File menu. Feature `new_file_menu`.
    NewFile,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    /// `id` lets `AddonMessage::Insert` add children later.
    Column {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        children: Vec<Node>,
    },
    Row {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        children: Vec<Node>,
    },
    /// A column that scrolls and fills the free height. New text keeps its end in view.
    Scroll {
        id: String,
        children: Vec<Node>,
        /// Turn this off for lists, which should stay where the user scrolled to.
        #[serde(default = "enabled")]
        follow: bool,
    },
    /// `id` lets `AddonMessage::Append` add to the text later.
    Text {
        #[serde(default)]
        id: Option<String>,
        text: String,
        #[serde(default)]
        muted: bool,
    },
    Code {
        #[serde(default)]
        id: Option<String>,
        text: String,
    },
    Button {
        id: String,
        label: String,
        #[serde(default)]
        primary: bool,
        #[serde(default = "enabled")]
        enabled: bool,
        /// Sends the text of this input with the click and empties it.
        #[serde(default)]
        submits: Option<String>,
    },
    Input {
        id: String,
        #[serde(default)]
        placeholder: String,
        /// The text of a new input. An id that the editor knows keeps its text.
        #[serde(default)]
        value: String,
        /// Grows with its text up to a few lines, and Enter sends it with the
        /// button that submits it while Shift-Enter starts a new line.
        #[serde(default, skip_serializing_if = "is_false")]
        multiline: bool,
    },
    /// All options stay visible, as in the settings of the editor.
    Select {
        id: String,
        options: Vec<String>,
        selected: usize,
    },
    /// A button that shows the chosen option and opens a list of them. Choosing one
    /// sends `HostMessage::Select`, the same as `Select`.
    Dropdown {
        id: String,
        options: Vec<DropdownOption>,
        selected: usize,
    },
    /// A box that sends `HostMessage::Click` and waits for a new view to change.
    Check {
        id: String,
        label: String,
        checked: bool,
        /// Levels of a tree.
        #[serde(default)]
        indent: u32,
    },
    /// Text that must not be overlooked.
    Alert { text: String },
    Divider,
    /// Markdown: headings, paragraphs, bold, italic, inline code, code blocks,
    /// lists, quotes and links. `AddonMessage::Append` streams into it, and the
    /// editor only parses again what changed.
    Markdown {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        text: String,
    },
    /// One message of a conversation, drawn by who wrote it.
    Message {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        role: Role,
        children: Vec<Node>,
    },
    /// A title that shows or hides its children. The editor opens and closes it
    /// by itself; `open` is how it starts.
    Collapsible {
        id: String,
        title: String,
        #[serde(default, skip_serializing_if = "is_false")]
        open: bool,
        children: Vec<Node>,
    },
    /// A framed group, such as a question that waits for an answer.
    Card {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default)]
        tone: Tone,
        children: Vec<Node>,
    },
    /// Small labels in a row. Clicking the cross of a removable one sends
    /// `HostMessage::Click` with its id.
    Chips { id: String, items: Vec<Chip> },
    /// A picture from a file, as wide as the panel at most.
    Image {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_height: Option<u32>,
    },
    /// Its children can be dragged into a document. Text lands where it is
    /// dropped; a picture is copied into the project and placed as a figure.
    /// `HostMessage::Dropped` says where.
    Draggable { id: String, payload: DragPayload, children: Vec<Node> },
    /// A node from a newer editor, which this one cannot draw and skips.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DragPayload {
    Text { text: String },
    /// An absolute path, such as a picture the add-on made.
    File { path: String },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Tool,
    System,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Info,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct Chip {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub removable: bool,
}

fn enabled() -> bool {
    true
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Default for Node {
    fn default() -> Self {
        Self::Column { id: None, children: Vec::new() }
    }
}

impl Node {
    /// The id that messages address this node by, if it has one.
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Column { id, .. } | Self::Row { id, .. } | Self::Text { id, .. } | Self::Code { id, .. } | Self::Markdown { id, .. } | Self::Message { id, .. } | Self::Card { id, .. } => {
                id.as_deref()
            }
            Self::Scroll { id, .. } | Self::Draggable { id, .. } | Self::Button { id, .. } | Self::Input { id, .. } | Self::Select { id, .. } | Self::Dropdown { id, .. } | Self::Check { id, .. } | Self::Collapsible { id, .. } | Self::Chips { id, .. } => {
                Some(id)
            }
            Self::Alert { .. } | Self::Divider | Self::Image { .. } | Self::Unknown => None,
        }
    }

    pub fn children(&self) -> &[Node] {
        match self {
            Self::Column { children, .. }
            | Self::Row { children, .. }
            | Self::Scroll { children, .. }
            | Self::Message { children, .. }
            | Self::Collapsible { children, .. }
            | Self::Card { children, .. }
            | Self::Draggable { children, .. } => children,
            _ => &[],
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Vec<Node>> {
        match self {
            Self::Column { children, .. }
            | Self::Row { children, .. }
            | Self::Scroll { children, .. }
            | Self::Message { children, .. }
            | Self::Collapsible { children, .. }
            | Self::Card { children, .. }
            | Self::Draggable { children, .. } => Some(children),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct DropdownOption {
    pub label: String,
    /// A second, muted line in the open list.
    #[serde(default)]
    pub description: String,
}

/// Lines from the add-on.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "message", rename_all = "snake_case")]
pub enum AddonMessage {
    /// Replaces the panel.
    SetView { view: Node },
    /// Adds text to the `Text`, `Code` or `Markdown` node with this id.
    Append { id: String, text: String },
    /// Adds `node` to the children of the node `parent`, at `index` or at the end.
    Insert {
        parent: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<usize>,
        node: Node,
    },
    /// Replaces the node with this id.
    Replace { id: String, node: Node },
    /// Removes the node with this id.
    Remove { id: String },
    /// A short note in the editor's status line, such as "Saved figure".
    Notify {
        text: String,
        #[serde(default)]
        tone: Tone,
    },
    /// Small facts in a line at the top of the panel, such as the model and
    /// how much of a limit is used, replacing the ones before. An item with
    /// options opens them, and choosing one sends `HostMessage::Select`; a
    /// plain item sends `HostMessage::Click`.
    SetStatus { items: Vec<StatusItem> },
    /// Which events the add-on wants, replacing an earlier choice. The editor
    /// does the work for an event only while someone wants it.
    Subscribe { events: Vec<EventKind> },
    /// The editor answers with `HostMessage::Reply` and the same `id`.
    Request { id: u64, request: Request },
    /// Replaces what this add-on offers in the citation picker.
    SetCitations { entries: Vec<CitationEntry> },
    /// Answers `HostMessage::CitationQuery`: offered keys whose source holds
    /// the query where the picker cannot see it, such as in the text of its
    /// PDF, best first. The picker lists them after its own matches while
    /// the query is still `query`. Feature `cite_query`.
    CitationHits { query: String, hits: Vec<CitationHit> },
    /// Answers `HostMessage::CitationFocus`: notes, highlights and links for
    /// the source the user looks at, which the editor shows in the citation
    /// picker's details and the hover card. Feature `cite_info`.
    CitationInfo {
        key: String,
        #[serde(default)]
        sections: Vec<InfoSection>,
        #[serde(default)]
        actions: Vec<InfoAction>,
    },
    /// Answers `HostMessage::SourceText`: the indexed text of a source in
    /// the user's library, whole passages for an agent to read. `scope` says
    /// what was read, such as which attachment and how long its text is, or
    /// why there is none; no passages means no text. Feature `source_text`.
    SourceText {
        key: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        scope: String,
        #[serde(default)]
        passages: Vec<SourcePassage>,
    },
    /// A line above a file of the project while it is open, such as where a
    /// managed bibliography comes from, with buttons that send
    /// `HostMessage::BannerAction`. `None` removes it. Feature `file_banner`.
    SetFileBanner {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        banner: Option<FileBanner>,
    },
    /// Shows this view above the editor, or closes it. `Enter` acts like the first
    /// enabled primary button and `Esc` closes it, which `HostMessage::DialogClosed`
    /// reports. Needs `Permission::LookupDoi` or `Permission::Citations`.
    SetDialog { view: Option<Node> },
}

/// For `AddonMessage::SetFileBanner`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct FileBanner {
    pub text: String,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<InfoAction>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct StatusItem {
    pub id: String,
    pub text: String,
    /// Shown on hover, for what does not fit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tooltip: String,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<DropdownOption>,
    #[serde(default)]
    pub selected: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// `HostMessage::ActiveFileChanged`.
    ActiveFile,
    /// `HostMessage::SelectionChanged`, a quarter second after the cursor stops.
    Selection,
    /// `HostMessage::Saved`, for any activation.
    Saved,
    /// `HostMessage::BuildFinished`.
    Build,
    /// `HostMessage::BuildStarted`.
    BuildStart,
    /// `HostMessage::DocumentChanged`, half a second after typing stops.
    Document,
    /// `HostMessage::ProjectOpened` and `HostMessage::ProjectClosed`.
    Project,
    /// `HostMessage::DiagnosticsChanged`.
    Diagnostics,
    /// `HostMessage::CitationQuery`. Feature `cite_query`.
    CitationQuery,
    /// `HostMessage::CitationFocus`. Feature `cite_info`.
    CitationFocus,
    /// `HostMessage::SourceText`. Feature `source_text`.
    SourceText,
}

/// A source for `Request::SyncManagedBib`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct ManagedEntry {
    /// Stable across syncs, such as `zotero:user:ABCD1234`.
    pub id: String,
    pub bibtex: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_key: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub doi: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub year: String,
}

/// What `Request::SyncManagedBib` did, by key.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    /// Edited by hand, so kept as they are.
    pub kept_edits: Vec<String>,
    /// Of `kept_edits`, those whose source changed since.
    pub changed_since_edit: Vec<String>,
    /// Gone from the source but cited, so kept.
    pub kept_cited: Vec<String>,
    pub removed: Vec<String>,
    /// Sources the project has in another bibliography, under these keys.
    pub elsewhere: Vec<String>,
    /// The bibliographies (project paths) that hold `elsewhere`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elsewhere_in: Vec<String>,
    /// Entries the source on this computer never held, kept as they are,
    /// such as after cloning the project to a computer whose Zotero has not
    /// synced yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_here: Vec<String>,
    /// How many entries the file holds now.
    pub entries: usize,
}

/// A titled piece of text about a source, for `AddonMessage::CitationInfo`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct InfoSection {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Passages marked in the source, such as highlights in its PDF, which
    /// the editor draws with their color. Feature `cite_marks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<InfoMark>,
}

/// A marked passage, for `InfoSection::marks`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct InfoMark {
    pub text: String,
    /// What the user wrote about it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// The page as the source labels it, such as `12` or `iv`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// `#rrggbb`, the color the user marked it with.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
}

/// A link the editor shows with a source; a click sends `HostMessage::CitationAction`.
/// In `AddonMessage::SetFileBanner`, a click sends `HostMessage::BannerAction`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct InfoAction {
    pub id: String,
    pub label: String,
    /// One of the editor's icons, such as `book`, `link` or `refresh`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
}

/// A piece of a source's text, for `AddonMessage::SourceText`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct SourcePassage {
    pub text: String,
    /// The page it starts on, as far as the text tells, else empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// Where it starts in the whole text, in characters.
    #[serde(default)]
    pub offset: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct CitationHit {
    /// A key from `SetCitations`.
    pub key: String,
    /// Where the query was found, such as `PDF: … the effect of noise on …`.
    #[serde(default)]
    pub snippet: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct CitationEntry {
    pub key: String,
    /// Shown beside the key and searched with it.
    pub detail: String,
    /// The entry itself, for a source the project does not have yet. When
    /// the user picks it, the editor adds it to the project's bibliography as
    /// `Request::AddBibEntry` does, and cites the key that got, or the key of
    /// the same work already there. Feature `bib_write`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bibtex: Option<String>,
    /// Use `key` as the key of the new entry, as a library that keeps its
    /// own keys wants, rather than one from the project's schema.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_key: bool,
    /// What the work is, so that the editor shows a source the project has
    /// already only once, under the key it has there, and shows the key a new
    /// one will get. The authors as BibTeX writes them (`Last, First and …`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub doi: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub year: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub authors: String,
    /// What kind of work it is, in Zotero's words (`journalArticle`, `book`,
    /// `bookSection`, `thesis`, `webpage`, …) or BibTeX's (`article`, …),
    /// which the editor shows as an icon.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub item_type: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "request", rename_all = "snake_case")]
pub enum Request {
    /// The files of the project without those that Git ignores, relative to it.
    ListFiles,
    /// An open document with its unsaved changes, else the file on disk.
    ReadFile { path: String },
    Search { query: String },
    Diagnostics,
    ActiveFile,
    /// Replaces `old`, which must occur exactly once, in the document. Saves nothing.
    /// `group` names the group of `BeginEdits` that it belongs to.
    EditFile {
        path: String,
        old: String,
        new: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
    },
    /// Creates the file and opens it with this unsaved text.
    CreateFile {
        path: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
    },
    /// Replaces a whole file on disk, and its document if open. Fails when that
    /// document has unsaved changes.
    WriteFile { path: String, text: String },
    /// Saves all documents and compiles. The reply comes when the build ends.
    /// `clean` deletes what earlier builds left first, which is slower.
    Compile {
        #[serde(default, skip_serializing_if = "is_false")]
        clean: bool,
    },
    /// Stops the running build, whose `Compile` replies fail.
    CancelBuild,
    /// Starts a group of edits that `DiscardEdits` can take back. Each `group`
    /// is tracked on its own, so that several clients of one add-on, such as
    /// two sessions of a connector, do not start or discard each other's edits.
    /// Without a name, the group is the add-on's default one.
    BeginEdits {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
    },
    /// Takes back the edits of the group since `BeginEdits`. In each file the
    /// text from before the group's first edit returns, so later edits to that
    /// file go with it, also those of other groups or the user.
    DiscardEdits {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
    },
    GetSecret { key: String },
    SetSecret { key: String, value: String },
    /// Writes a citation of this key at the cursor, in the form of the document.
    /// Elsewhere the key goes to the clipboard. The reply says which, as text.
    InsertCitation { key: String },
    /// Opens the file and puts the cursor there. Lines and columns start at 1.
    Reveal {
        path: String,
        #[serde(default)]
        line: Option<usize>,
        #[serde(default)]
        column: Option<usize>,
    },
    /// The root, the main file and its language, and whether its compiler is there.
    ProjectInfo,
    /// The end of the last build's output.
    BuildLog {
        #[serde(default)]
        max_bytes: Option<usize>,
    },
    /// The pages of the PDF and the one in view.
    PdfInfo,
    /// The text of a page of the PDF, the one in view by default. Pages start at 1.
    PdfText {
        #[serde(default)]
        page: Option<usize>,
    },
    /// A page of the PDF as a PNG file, which the reply names. It lies in a
    /// folder only this user can read and goes when the editor quits.
    PdfPage {
        #[serde(default)]
        page: Option<usize>,
        #[serde(default)]
        width: Option<u32>,
    },
    /// The entries of the project's bibliography files.
    BibEntries,
    /// A map of the whole project for finding one's way in it without reading
    /// it all: each source file with its headings, figures, tables, labels and
    /// words, open documents with their unsaved text. Small even for a book.
    Outline,
    /// Puts text at the cursor of the open document, in place of the selection.
    InsertText { text: String },
    /// Puts text at a place in a file, which opens if it is not. Lines and
    /// columns start at 1, and a column past the end means the end of the line.
    InsertAt { path: String, line: usize, column: usize, text: String },
    /// Copies a file from anywhere, such as a picture the user dropped, into the
    /// project. `dest` is relative to it; an existing file gets a number. The
    /// reply is the path it got, as text.
    CopyIntoProject { source: String, dest: String },
    /// Shows changes to a file for the user to accept or reject, block by
    /// block, before anything changes. Either `edits`, each `old` occurring
    /// once, or the whole new `text`. The reply comes when every block is
    /// decided, or the review ends early.
    ProposeEdits {
        path: String,
        /// What the change is for, shown above it.
        #[serde(default)]
        title: String,
        #[serde(default)]
        edits: Vec<TextEdit>,
        #[serde(default)]
        text: Option<String>,
    },
    /// Ends an open review of the file without changing it.
    CancelReview { path: String },
    /// The open documents, in the order of their tabs.
    OpenDocuments,
    /// Saves one open document. A file that is not open has nothing to save.
    SaveFile { path: String },
    /// Renames or moves a file or folder in the project. Open documents follow
    /// it with their unsaved text. The reply is the new path, as `Reply::File`.
    RenameFile { from: String, to: String },
    /// Moves a file or folder to the Trash, from where Finder can put it back.
    /// Fails while one of its documents has unsaved changes.
    DeleteFile { path: String },
    /// The cursor, selection and visible lines of the active document.
    Selection,
    /// Where a source line lies in the PDF, from SyncTeX. Lines start at 1.
    /// Fails with the reason when there is no SyncTeX data, such as for Typst.
    SourceToPdf { path: String, line: usize },
    /// The source line of a point on a page, from SyncTeX. Pages start at 1,
    /// and `x` and `y` are PDF points from the top left of the page.
    PdfToSource { page: usize, x: f32, y: f32 },
    /// Makes the change of a `FixInfo` from `Diagnostics` or `PackageHints`.
    ApplyFix { id: String },
    /// The branch of the project's Git repository and its changed files.
    GitStatus,
    /// The changes of a file, or of all changed files without `path`, as a
    /// unified diff without context lines.
    GitDiff {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default)]
        against: DiffBase,
    },
    /// The last commits, newest first, 50 by default.
    GitLog {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<usize>,
    },
    /// Missing and unused LaTeX packages in the whole project.
    PackageHints,
    /// Labels and citation keys with the places that use them, and what is
    /// missing or unused.
    References,
    /// The words of the main document with what it includes, or of one file.
    WordCount {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// The bookmarks of the PDF.
    PdfOutline,
    /// Where text occurs in the PDF, ignoring case. At most 200 hits.
    PdfSearch { query: String },
    /// The text selected in the PDF view, as `Reply::Text`, empty for none.
    PdfSelection,
    /// Adds one BibTeX entry to the project's own bibliography, the first
    /// `.bib` it declares that no add-on manages. Nothing already in the file
    /// changes. When the same work is there (key, DOI, or title and year),
    /// nothing is written and the reply names its key. `key` keeps the key a
    /// document already cites; without it, `citation_key` of `.editor.toml`
    /// makes one. Fields follow the backend: BibTeX gets `journal` and `year`
    /// for biblatex's `journaltitle` and `date`. Feature `bib_write`.
    AddBibEntry {
        bibtex: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// Keeps a `.bib` file, relative to the project, in step with what a
    /// reference manager holds, such as a Zotero collection. The user may edit
    /// the file: an entry changed by hand is never overwritten again, one the
    /// user deletes stays out, and entries the user adds stay. A new source
    /// gets a key from the project's schema (or its own, with `keep_key`) that
    /// never changes; one the project has elsewhere is not written twice; one
    /// gone from the manager is removed unless the document cites it. Nothing
    /// is written when nothing changed. Feature `bib_sync`.
    SyncManagedBib { path: String, note: String, entries: Vec<ManagedEntry> },
    /// Adds a `.bib` file, relative to the project, to the document's
    /// bibliographies as the document declares them: one more
    /// `\addbibresource`, a longer `\bibliography{…}` or `#bibliography(…)`.
    /// No style, no package, nothing else. Fails with advice when the document
    /// has no bibliography yet. Feature `bib_sync`.
    DeclareBibliography { path: String },
    /// Shows a PDF from outside the project, such as a paper from a reference
    /// manager, beside the document for reading. The build's PDF stays.
    /// `page` starts at 1. Feature `open_pdf`.
    OpenPdf {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<usize>,
    },
    /// Opens a link in the program the system has for it, such as
    /// `zotero://select/library/items/ABCD1234`. Only `https:` and the
    /// add-on's own schemes from the manifest (`url_schemes`). Feature `open_url`.
    OpenUrl { url: String },
}

/// What `Request::GitDiff` compares the text of a document with.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffBase {
    /// The last commit, with unsaved changes counting.
    #[default]
    Head,
    /// The file on disk, so only unsaved changes show.
    Working,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct TextEdit {
    pub old: String,
    pub new: String,
}

impl Request {
    pub fn permission(&self) -> Permission {
        match self {
            Self::ListFiles
            | Self::ReadFile { .. }
            | Self::Search { .. }
            | Self::Diagnostics
            | Self::ActiveFile
            | Self::Reveal { .. }
            | Self::ProjectInfo
            | Self::BuildLog { .. }
            | Self::PdfInfo
            | Self::PdfText { .. }
            | Self::PdfPage { .. }
            | Self::BibEntries
            | Self::Outline
            | Self::OpenDocuments
            | Self::Selection
            | Self::SourceToPdf { .. }
            | Self::PdfToSource { .. }
            | Self::GitStatus
            | Self::GitDiff { .. }
            | Self::GitLog { .. }
            | Self::PackageHints
            | Self::References
            | Self::WordCount { .. }
            | Self::PdfOutline
            | Self::PdfSearch { .. }
            | Self::PdfSelection => Permission::ReadProject,
            Self::EditFile { .. }
            | Self::CreateFile { .. }
            | Self::WriteFile { .. }
            | Self::BeginEdits { .. }
            | Self::DiscardEdits { .. }
            | Self::InsertText { .. }
            | Self::InsertAt { .. }
            | Self::CopyIntoProject { .. }
            | Self::ProposeEdits { .. }
            | Self::CancelReview { .. }
            | Self::RenameFile { .. }
            | Self::DeleteFile { .. }
            | Self::ApplyFix { .. } => Permission::EditDocuments,
            Self::Compile { .. } | Self::CancelBuild | Self::SaveFile { .. } => Permission::Compile,
            Self::GetSecret { .. } | Self::SetSecret { .. } => Permission::Secrets,
            Self::InsertCitation { .. } | Self::AddBibEntry { .. } | Self::OpenPdf { .. } | Self::OpenUrl { .. } => Permission::Citations,
            Self::SyncManagedBib { .. } | Self::DeclareBibliography { .. } => Permission::EditDocuments,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub path: String,
    /// Starts at 1.
    pub line: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct DiagnosticInfo {
    pub path: Option<String>,
    pub line: Option<usize>,
    pub error: bool,
    pub message: String,
    /// Starts at 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    /// `error` or `warning`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub severity: String,
    /// What the editor makes of `message`, in plain words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    /// Advice from the editor and the compiler, one per line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The source text TeX had read when it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<FixInfo>,
}

/// A change the editor can make by itself, through `Request::ApplyFix`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct FixInfo {
    /// Such as `add_package:amsmath`. It stays the same across builds.
    pub id: String,
    /// Such as `Add \usepackage{amsmath}`.
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ActiveFile {
    pub path: String,
    /// Starts at 1.
    pub line: usize,
    pub selection: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ProjectInfo {
    pub root: String,
    /// Relative to the root.
    pub main: Option<String>,
    /// `latex`, `typst` or `markdown`.
    pub language: Option<String>,
    /// The program that compiles it, such as `pdflatex` or `typst`.
    pub compiler: Option<String>,
    pub compiler_ready: bool,
    /// As `.editor.toml` names it: `pdflatex`, `lualatex`, `tectonic`,
    /// `typst` or `pandoc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// Whether a build runs now.
    #[serde(default)]
    pub building: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct BibInfo {
    pub key: String,
    pub authors: String,
    pub year: String,
    pub title: String,
    pub venue: String,
    /// The file it is in, relative to the project.
    pub file: String,
    /// Such as `article`, in lowercase.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub entry_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub doi: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// The entry as written in the file, from `@` to its closing brace.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub raw: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct OpenDocument {
    /// Relative to the project, or absolute for a file outside it.
    pub path: String,
    pub unsaved: bool,
    pub active: bool,
}

/// A place in a document. Lines and columns start at 1, and columns count
/// characters.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct TextPoint {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct SelectionInfo {
    pub path: String,
    /// The cursor, which is one end of the selection.
    pub cursor: TextPoint,
    /// Both the cursor when nothing is selected.
    pub start: TextPoint,
    pub end: TextPoint,
    pub text: String,
    /// The first and last line on screen, `None` before the document was drawn.
    #[serde(default)]
    pub visible: Option<LineRange>,
}

/// Lines from `first` to `last`, both included, from 1.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct LineRange {
    pub first: usize,
    pub last: usize,
}

/// A rectangle on a page of the PDF, in points from its top left.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct PdfRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PdfHit {
    /// Starts at 1.
    pub page: usize,
    /// One per line that the hit spans.
    pub rects: Vec<PdfRect>,
    /// The line around the hit.
    pub context: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct PdfOutlineEntry {
    pub title: String,
    /// 0 for the top level.
    pub level: usize,
    /// Starts at 1.
    pub page: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct GitStatusInfo {
    /// `None` on a detached HEAD.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<GitFileInfo>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct GitFileInfo {
    /// Relative to the root of the repository, which can lie above the project.
    pub path: String,
    /// The earlier name of a renamed file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    /// The letter of the change in the index, such as `M` or `A`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<String>,
    /// The letter of the change in the working tree. `?` means untracked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unstaged: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub conflicted: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct GitCommitInfo {
    pub hash: String,
    pub author: String,
    /// Such as `2 hours ago`.
    pub age: String,
    /// Such as `HEAD -> main` and `origin/main`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    pub subject: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct PackageHintInfo {
    /// Relative to the project.
    pub path: String,
    /// Starts at 1.
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub fix: FixInfo,
}

/// A place in a source file, relative to the project. Lines start at 1.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct SourcePlace {
    pub path: String,
    pub line: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct LabelInfo {
    pub name: String,
    /// Where it is defined.
    pub path: String,
    pub line: usize,
    /// The `\ref` and its kin, or `@` in Typst, that point to it.
    pub uses: Vec<SourcePlace>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct CitationInfo {
    pub key: String,
    /// Whether a bibliography file of the project has the key.
    pub defined: bool,
    pub uses: Vec<SourcePlace>,
}

/// A use of a name that nothing defines.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct MissingName {
    pub name: String,
    pub path: String,
    pub line: usize,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct ReferenceReport {
    /// By name.
    pub labels: Vec<LabelInfo>,
    /// Every key that the documents cite, by key.
    pub citations: Vec<CitationInfo>,
    pub undefined_refs: Vec<MissingName>,
    pub undefined_citations: Vec<MissingName>,
    /// Labels that nothing points to.
    pub unused_labels: Vec<String>,
    /// Bibliography keys that no document cites. Empty after `\nocite{*}`.
    pub unused_entries: Vec<String>,
    /// Second and later definitions of a label, which LaTeX only warns about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicate_labels: Vec<MissingName>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct WordCountInfo {
    /// The main document, or the file asked for, relative to the project.
    pub path: String,
    /// `body`, `headings` and `captions` together.
    pub total: usize,
    pub body: usize,
    pub headings: usize,
    pub captions: usize,
    /// Formulas, which the total leaves out.
    pub inline_math: usize,
    pub display_math: usize,
    pub sections: Vec<SectionWords>,
    /// Included files that could not be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct SectionWords {
    pub title: String,
    pub words: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct FileOutline {
    /// Relative to the project.
    pub path: String,
    pub words: usize,
    pub lines: usize,
    pub entries: Vec<OutlineEntry>,
    /// `\label` names, which `\ref` points to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct OutlineEntry {
    /// `section`, `figure`, `table` or `references`.
    pub kind: String,
    /// 1 for a part or chapter in LaTeX, a `=` heading in Typst, and so on down.
    pub level: usize,
    pub title: String,
    /// Starts at 1.
    pub line: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    Done,
    Files { files: Vec<String> },
    Text { text: String },
    Hits { hits: Vec<SearchHit> },
    Diagnostics { diagnostics: Vec<DiagnosticInfo> },
    Active { file: Option<ActiveFile> },
    Compiled { success: bool, diagnostics: Vec<DiagnosticInfo> },
    Secret { value: Option<String> },
    Project { project: ProjectInfo },
    /// `page` is the one in view, from 1.
    Pdf { pages: usize, page: usize },
    File { path: String },
    Bib { entries: Vec<BibInfo> },
    /// The main file first, then the others by path.
    Outline { main: Option<String>, files: Vec<FileOutline> },
    /// The blocks of a review by their order in the file, from 0.
    Reviewed { accepted: Vec<usize>, rejected: Vec<usize> },
    Documents { documents: Vec<OpenDocument> },
    /// `None` when no document is active.
    Selection { selection: Option<SelectionInfo> },
    /// Where a source line lies in the PDF. `page` starts at 1.
    PdfPlace { page: usize, rect: PdfRect },
    SourcePlace { place: SourcePlace },
    GitStatus { status: GitStatusInfo },
    Commits { commits: Vec<GitCommitInfo> },
    PackageHints { hints: Vec<PackageHintInfo> },
    References { references: ReferenceReport },
    WordCount { count: WordCountInfo },
    PdfOutline { entries: Vec<PdfOutlineEntry> },
    PdfHits { hits: Vec<PdfHit> },
    /// For `SyncManagedBib`.
    Synced { report: SyncReport },
    /// For `AddBibEntry`: `added` is false when the same work was there
    /// already, and `reason` says how it was found.
    BibAdded {
        key: String,
        /// Relative to the project.
        file: String,
        added: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        reason: String,
    },
}

/// Lines to the add-on.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "message", rename_all = "snake_case")]
pub enum HostMessage {
    /// The first message. Without a project, requests about files fail.
    Init {
        api: u32,
        project: Option<String>,
        /// The version of the editor, for messages to the user.
        #[serde(default)]
        host_version: String,
        /// See `FEATURES`.
        #[serde(default)]
        features: Vec<String>,
        /// A folder of its own for data, which goes when the add-on is
        /// uninstalled. Feature `data_dir`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data_dir: Option<String>,
    },
    Reply { id: u64, result: Result<Reply, String> },
    Click { id: String },
    /// A button with `submits` was clicked.
    Submit { id: String, text: String },
    Select { id: String, selected: usize },
    /// A document was saved. Only for add-ons with `Activation::Project`.
    Saved { path: String },
    /// The user chose an entry that this add-on offered.
    /// The user looks at this source, in the citation picker or the hover
    /// card of a key. `key` is the key of the row or the document, `doi` and
    /// `title` what the project knows of it. Only for add-ons that subscribe
    /// to `citation_focus`. Answer with `AddonMessage::CitationInfo`.
    CitationFocus {
        key: String,
        #[serde(default)]
        doi: String,
        #[serde(default)]
        title: String,
    },
    /// The user clicked one of the links from `AddonMessage::CitationInfo`.
    CitationAction { key: String, id: String },
    /// The user clicked a button of `AddonMessage::SetFileBanner`.
    BannerAction { path: String, id: String },
    /// The user typed this into the citation picker and paused. Only for
    /// add-ons that subscribe to `citation_query`, and only for queries of
    /// three letters or more. Answer with `AddonMessage::CitationHits`.
    CitationQuery { query: String },
    /// An agent reads the text of a source in the user's library, such as
    /// the indexed text of its PDF. An empty `query` asks for the beginning,
    /// up to `around` characters (at most 20000); else up to 5 passages of
    /// about `around` characters (default 1500, at most 6000) around the
    /// best matches. `doi` and `title` are what the project knows of `key`.
    /// Only for add-ons that subscribe to `source_text`. Answer with
    /// `AddonMessage::SourceText`.
    SourceText {
        key: String,
        #[serde(default)]
        query: String,
        #[serde(default)]
        around: usize,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        doi: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        title: String,
    },
    CitationPicked {
        key: String,
        /// The key the editor cited, when it differs from `key` because the
        /// entry got a key of its own or the same work was there already.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cited: Option<String>,
    },
    /// The user asked to look up a DOI. `suggestion` is the selection or clipboard
    /// if it looks like a DOI or arXiv id, else empty.
    LookupDoi { suggestion: String },
    /// The user closed the dialog.
    DialogClosed,
    /// A `Draggable` was dropped into a document, which put it at this line.
    Dropped { id: String, path: String, line: usize },
    /// The user ran a command of the add-on, with where the cursor was.
    Command { id: String, context: Option<ActiveFile> },
    /// Another document became active, or none.
    ActiveFileChanged { path: Option<String> },
    /// Where the cursor rests. Lines and columns start at 1.
    SelectionChanged { path: String, line: usize, column: usize, selected_chars: usize },
    BuildFinished { success: bool, errors: usize, warnings: usize },
    BuildStarted,
    /// The text of a document changed, by typing or otherwise. Comes half a
    /// second after the changes stop, once per document.
    DocumentChanged { path: String },
    /// The project the add-on works on. The program starts again for each
    /// project, so this comes once, right after it subscribes.
    ProjectOpened { root: String },
    /// The project closes, and stdin with it.
    ProjectClosed,
    /// A build brought new diagnostics, which `Request::Diagnostics` lists.
    DiagnosticsChanged { errors: usize, warnings: usize },
    /// Files dropped on the panel. Absolute paths.
    FilesDropped { paths: Vec<String> },
    /// A picture pasted into an input of the panel, saved as a PNG file.
    ImagePasted { path: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_reads_with_defaults() {
        let message: AddonMessage = serde_json::from_str(
            r#"{"message":"set_view","view":{"type":"column","children":[
                {"type":"text","text":"a"},
                {"type":"button","id":"b","label":"Go"}
            ]}}"#,
        )
        .unwrap();
        let AddonMessage::SetView { view: Node::Column { children, .. } } = message else {
            panic!("not a column");
        };
        assert_eq!(children[0], Node::Text { id: None, text: "a".to_string(), muted: false });
        assert_eq!(
            children[1],
            Node::Button { id: "b".to_string(), label: "Go".to_string(), primary: false, enabled: true, submits: None }
        );
    }

    #[test]
    fn manifest_defaults_to_starting_with_the_panel() {
        let manifest: Manifest =
            toml::from_str("id = \"a\"\nname = \"A\"\nversion = \"1\"\nauthor = \"B\"\napi = 1\nprogram = \"a\"\n").unwrap();
        assert_eq!(manifest.activation, vec![Activation::Panel]);
        assert_eq!(manifest.description, "");
    }

    #[test]
    fn commands_come_from_the_manifest() {
        let manifest: Manifest = toml::from_str(
            "id = \"a\"\nname = \"A\"\nversion = \"1\"\nauthor = \"B\"\napi = 2\nprogram = \"a\"\n[[commands]]\nid = \"ask\"\nlabel = \"Ask about the selection\"\nkeys = [\"secondary-shift-k\"]\nmenus = [\"editor\"]\n",
        )
        .unwrap();
        assert_eq!(manifest.commands, [AddonCommand { id: "ask".into(), label: "Ask about the selection".into(), keys: vec!["secondary-shift-k".into()], menus: vec![CommandMenu::Editor] }]);
    }

    #[test]
    fn scroll_follows_unless_told_otherwise() {
        let scroll: Node = serde_json::from_str(r#"{"type":"scroll","id":"s","children":[]}"#).unwrap();
        assert!(matches!(scroll, Node::Scroll { follow: true, .. }));
    }

    #[test]
    fn messages_stay_on_one_line() {
        let message = HostMessage::Submit { id: "a".to_string(), text: "line\nbreak".to_string() };
        let line = serde_json::to_string(&message).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<HostMessage>(&line).unwrap(), message);
    }

    #[test]
    fn a_node_from_a_newer_editor_is_skipped() {
        let view: Node = serde_json::from_str(r#"{"type":"column","children":[{"type":"hologram","depth":3},{"type":"divider"}]}"#).unwrap();
        assert_eq!(view.children(), [Node::Unknown, Node::Divider]);
    }

    /// The wire format of version 2, written out, so that a change to it shows
    /// in review and add-ons in other repositories can rely on it.
    #[test]
    fn version_two_reads_as_written() {
        let cases: &[(&str, AddonMessage)] = &[
            (
                r#"{"message":"insert","parent":"chat","node":{"type":"message","id":"m1","role":"assistant","children":[{"type":"markdown","id":"t1","text":"**Hi**"}]}}"#,
                AddonMessage::Insert {
                    parent: "chat".into(),
                    index: None,
                    node: Node::Message {
                        id: Some("m1".into()),
                        role: Role::Assistant,
                        children: vec![Node::Markdown { id: Some("t1".into()), text: "**Hi**".into() }],
                    },
                },
            ),
            (r#"{"message":"replace","id":"m1","node":{"type":"divider"}}"#, AddonMessage::Replace { id: "m1".into(), node: Node::Divider }),
            (r#"{"message":"remove","id":"m1"}"#, AddonMessage::Remove { id: "m1".into() }),
            (r#"{"message":"notify","text":"Saved","tone":"success"}"#, AddonMessage::Notify { text: "Saved".into(), tone: Tone::Success }),
            (
                r#"{"message":"set_view","view":{"type":"card","tone":"warning","children":[{"type":"chips","id":"c","items":[{"id":"x","label":"main.tex","removable":true}]},{"type":"collapsible","id":"k","title":"Read main.tex","children":[]},{"type":"image","path":"/tmp/a.png","max_height":200}]}}"#,
                AddonMessage::SetView {
                    view: Node::Card {
                        id: None,
                        tone: Tone::Warning,
                        children: vec![
                            Node::Chips { id: "c".into(), items: vec![Chip { id: "x".into(), label: "main.tex".into(), removable: true }] },
                            Node::Collapsible { id: "k".into(), title: "Read main.tex".into(), open: false, children: vec![] },
                            Node::Image { path: "/tmp/a.png".into(), max_height: Some(200) },
                        ],
                    },
                },
            ),
        ];
        for (json, message) in cases {
            assert_eq!(&serde_json::from_str::<AddonMessage>(json).unwrap(), message, "{json}");
            assert_eq!(serde_json::to_string(message).unwrap(), *json);
        }
        let init: HostMessage = serde_json::from_str(r#"{"message":"init","api":1,"project":null}"#).unwrap();
        assert_eq!(init, HostMessage::Init { api: 1, project: None, host_version: String::new(), features: Vec::new(), data_dir: None });
    }

    #[test]
    fn requests_name_their_permission() {
        assert_eq!(Request::ListFiles.permission(), Permission::ReadProject);
        assert_eq!(Request::Compile { clean: false }.permission(), Permission::Compile);
        assert_eq!(Request::DeleteFile { path: "a.tex".to_string() }.permission(), Permission::EditDocuments);
        assert_eq!(Request::RenameFile { from: "a".to_string(), to: "b".to_string() }.permission(), Permission::EditDocuments);
        assert_eq!(Request::GitDiff { path: None, against: DiffBase::Head }.permission(), Permission::ReadProject);
        assert_eq!(Request::InsertCitation { key: "k".to_string() }.permission(), Permission::Citations);
        assert_eq!(Request::GetSecret { key: "k".to_string() }.permission(), Permission::Secrets);
    }

    /// Requests of an older add-on still read after their variants grew fields.
    #[test]
    fn grown_requests_read_as_before() {
        let compile: Request = serde_json::from_str(r#"{"request":"compile"}"#).unwrap();
        assert_eq!(compile, Request::Compile { clean: false });
        assert_eq!(serde_json::to_string(&compile).unwrap(), r#"{"request":"compile"}"#);
        let begin: Request = serde_json::from_str(r#"{"request":"begin_edits"}"#).unwrap();
        assert_eq!(begin, Request::BeginEdits { group: None });
        assert_eq!(serde_json::to_string(&begin).unwrap(), r#"{"request":"begin_edits"}"#);
        let edit: Request = serde_json::from_str(r#"{"request":"edit_file","path":"a.tex","old":"x","new":"y"}"#).unwrap();
        assert_eq!(edit, Request::EditFile { path: "a.tex".into(), old: "x".into(), new: "y".into(), group: None });
        let diagnostic: DiagnosticInfo = serde_json::from_str(r#"{"path":null,"line":null,"error":true,"message":"m"}"#).unwrap();
        assert_eq!(diagnostic, DiagnosticInfo { error: true, message: "m".into(), ..Default::default() });
    }

    /// The wire format of the connector requests, written out like version 2.
    #[test]
    fn connector_requests_read_as_written() {
        let cases: &[(&str, Request)] = &[
            (r#"{"request":"discard_edits","group":"s1"}"#, Request::DiscardEdits { group: Some("s1".into()) }),
            (r#"{"request":"compile","clean":true}"#, Request::Compile { clean: true }),
            (r#"{"request":"git_diff","path":"a.tex","against":"working"}"#, Request::GitDiff { path: Some("a.tex".into()), against: DiffBase::Working }),
            (r#"{"request":"pdf_to_source","page":2,"x":10.5,"y":20.0}"#, Request::PdfToSource { page: 2, x: 10.5, y: 20.0 }),
            (r#"{"request":"word_count"}"#, Request::WordCount { path: None }),
            (r#"{"request":"apply_fix","id":"add_package:amsmath"}"#, Request::ApplyFix { id: "add_package:amsmath".into() }),
        ];
        for (json, request) in cases {
            assert_eq!(&serde_json::from_str::<Request>(json).unwrap(), request, "{json}");
            assert_eq!(serde_json::to_string(request).unwrap(), *json);
        }
        let reply = Reply::PdfPlace { page: 1, rect: PdfRect { left: 1.0, top: 2.0, right: 3.0, bottom: 4.0 } };
        assert_eq!(serde_json::to_string(&reply).unwrap(), r#"{"reply":"pdf_place","page":1,"rect":{"left":1.0,"top":2.0,"right":3.0,"bottom":4.0}}"#);
        let event = HostMessage::DocumentChanged { path: "a.tex".into() };
        assert_eq!(serde_json::to_string(&event).unwrap(), r#"{"message":"document_changed","path":"a.tex"}"#);
        assert_eq!(serde_json::to_string(&EventKind::BuildStart).unwrap(), r#""build_start""#);
        assert_eq!(serde_json::to_string(&Permission::ExternalAccess).unwrap(), r#""external_access""#);
    }

    #[test]
    fn source_text_reads_as_written() {
        let ask: HostMessage = serde_json::from_str(r#"{"message":"source_text","key":"hogan2021"}"#).unwrap();
        assert_eq!(ask, HostMessage::SourceText { key: "hogan2021".into(), query: String::new(), around: 0, doi: String::new(), title: String::new() });
        let ask = HostMessage::SourceText { key: "k".into(), query: "open world".into(), around: 1500, doi: "10.1/x".into(), title: String::new() };
        let line = r#"{"message":"source_text","key":"k","query":"open world","around":1500,"doi":"10.1/x"}"#;
        assert_eq!(serde_json::to_string(&ask).unwrap(), line);
        assert_eq!(serde_json::from_str::<HostMessage>(line).unwrap(), ask);
        let answer = AddonMessage::SourceText {
            key: "k".into(),
            title: "Knowledge Graphs".into(),
            scope: "PDF text".into(),
            passages: vec![SourcePassage { text: "the open world".into(), page: "12".into(), offset: 40 }, SourcePassage { text: "more".into(), page: String::new(), offset: 900 }],
        };
        let line = r#"{"message":"source_text","key":"k","title":"Knowledge Graphs","scope":"PDF text","passages":[{"text":"the open world","page":"12","offset":40},{"text":"more","offset":900}]}"#;
        assert_eq!(serde_json::to_string(&answer).unwrap(), line);
        assert_eq!(serde_json::from_str::<AddonMessage>(line).unwrap(), answer);
        let bare: AddonMessage = serde_json::from_str(r#"{"message":"source_text","key":"k"}"#).unwrap();
        assert_eq!(bare, AddonMessage::SourceText { key: "k".into(), title: String::new(), scope: String::new(), passages: Vec::new() });
        assert_eq!(serde_json::to_string(&EventKind::SourceText).unwrap(), r#""source_text""#);
        assert!(FEATURES.contains(&"source_text"));
    }

    #[test]
    fn bib_write_reads_as_written() {
        let cases: &[(&str, Request)] = &[
            (r#"{"request":"add_bib_entry","bibtex":"@book{x,}"}"#, Request::AddBibEntry { bibtex: "@book{x,}".into(), key: None }),
            (r#"{"request":"add_bib_entry","bibtex":"@book{x,}","key":"fehlt2024"}"#, Request::AddBibEntry { bibtex: "@book{x,}".into(), key: Some("fehlt2024".into()) }),
            (
                r#"{"request":"sync_managed_bib","path":"references.bib","note":"Kept by Zotero","entries":[{"id":"z:A","bibtex":"@book{x,}"}]}"#,
                Request::SyncManagedBib { path: "references.bib".into(), note: "Kept by Zotero".into(), entries: vec![ManagedEntry { id: "z:A".into(), bibtex: "@book{x,}".into(), ..ManagedEntry::default() }] },
            ),
            (r#"{"request":"declare_bibliography","path":"references.bib"}"#, Request::DeclareBibliography { path: "references.bib".into() }),
            (r#"{"request":"open_pdf","path":"/p/a.pdf","page":3}"#, Request::OpenPdf { path: "/p/a.pdf".into(), page: Some(3) }),
        ];
        for (json, request) in cases {
            assert_eq!(&serde_json::from_str::<Request>(json).unwrap(), request, "{json}");
            assert_eq!(serde_json::to_string(request).unwrap(), *json);
        }
        assert_eq!(cases[0].1.permission(), Permission::Citations);
        assert_eq!(cases[2].1.permission(), Permission::EditDocuments);
        let reply = Reply::BibAdded { key: "kim2020".into(), file: "refs.bib".into(), added: false, reason: "DOI".into() };
        assert_eq!(serde_json::to_string(&reply).unwrap(), r#"{"reply":"bib_added","key":"kim2020","file":"refs.bib","added":false,"reason":"DOI"}"#);
    }

    fn manifest(extra: &str) -> Manifest {
        toml::from_str(&format!("id = \"a\"\nname = \"A\"\nversion = \"1\"\nauthor = \"x\"\napi = 2\nprogram = \"a\"\n{extra}")).unwrap()
    }

    #[test]
    fn activation_takes_one_moment_or_a_list() {
        assert_eq!(manifest("").activation, vec![Activation::Panel]);
        assert_eq!(manifest("activation = \"project\"").activation, vec![Activation::Project]);
        let many = manifest("activation = [\"citations\", \"file:*.bib\", \"language:typst\"]");
        assert_eq!(many.activation, vec![Activation::Citations, Activation::File("*.bib".into()), Activation::Language("typst".into())]);
        assert!(many.opens_with("refs.BIB"));
        assert!(many.opens_with("main.typ"));
        assert!(!many.opens_with("main.tex"));
        assert_eq!(manifest("activation = [\"contains:.editor/zotero.json\"]").activation, vec![Activation::Contains(".editor/zotero.json".into())]);
        for outside in ["contains:../x", "contains:/etc/x", "contains:", "contains:C:/x"] {
            assert!(toml::from_str::<Manifest>(&format!("id = \"a\"\nname = \"A\"\nversion = \"1\"\nauthor = \"x\"\napi = 2\nprogram = \"a\"\nactivation = \"{outside}\"")).is_err(), "{outside}");
        }
        assert!(toml::from_str::<Manifest>("id = \"a\"\nname = \"A\"\nversion = \"1\"\nauthor = \"x\"\napi = 2\nprogram = \"a\"\nactivation = \"language:cobol\"").is_err());
    }

    #[test]
    fn patterns_match_names() {
        assert!(matches_pattern("*.bib", "refs.bib"));
        assert!(matches_pattern("main.tex", "Main.TEX"));
        assert!(matches_pattern("*refs*.bib", "my-refs-2.bib"));
        assert!(!matches_pattern("*.bib", "refs.bibx"));
        assert!(!matches_pattern("a*a", "a"));
        assert!(matches_pattern("*", "anything"));
    }

    #[test]
    fn editor_range() {
        assert_eq!(manifest("editor = \">=0.2.0\"").oldest_editor(), Some("0.2.0"));
        assert_eq!(manifest("").oldest_editor(), None);
    }
}
