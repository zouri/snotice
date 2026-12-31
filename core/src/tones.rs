//! Stable IDs for rule sounds. Native notification sound settings are separate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    Chime,
    Drop,
    Rise,
}

impl Builtin {
    pub const ALL: [Self; 3] = [Self::Chime, Self::Drop, Self::Rise];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Chime => "builtin:chime",
            Self::Drop => "builtin:drop",
            Self::Rise => "builtin:rise",
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Chime => "清铃",
            Self::Drop => "水滴",
            Self::Rise => "上行",
        }
    }
}
pub const DEFAULT_TONE: &str = Builtin::Chime.id();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone<'a> {
    Builtin(Builtin),
    System(&'a str),
    Custom(&'a str),
}

impl<'a> Tone<'a> {
    pub fn parse(id: &'a str) -> Result<Self, &'static str> {
        if let Some(tone) = Builtin::ALL.into_iter().find(|b| b.id() == id) {
            return Ok(Self::Builtin(tone));
        }
        let (kind, file) = id.split_once(':').ok_or("提示音无效")?;
        if file.is_empty() || file.starts_with('.') || file.contains(['/', '\\', ':', '\0']) {
            return Err("提示音文件名无效");
        }
        if file.len() > 1024 {
            return Err("提示音文件名过长");
        }
        match kind {
            "system" => Ok(Self::System(file)),
            "custom" => Ok(Self::Custom(file)),
            _ => Err("提示音无效"),
        }
    }
}
