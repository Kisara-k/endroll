//! The name of a program that acts for the user, as the history shows it.
use std::collections::HashSet;
use std::fmt;
use std::sync::{Mutex, PoisonError};

const MAX_CHARS: usize = 40;

/// Cheap to copy: each different name is kept once, for as long as the program runs. Empty when the
/// agent gave none.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AgentName(&'static str);

impl AgentName {
    pub fn new(name: &str) -> Self {
        static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .chars()
            .take(MAX_CHARS)
            .collect();
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = kept.get_or_insert_default();
        if let Some(known) = kept.get(name.as_str()) {
            return Self(known);
        }
        let name: &'static str = name.leak();
        kept.insert(name);
        Self(name)
    }
    /// Empty when the agent gave no name.
    pub fn as_str(self) -> &'static str {
        self.0
    }
}

/// The name for a sentence: "An agent" when there is none.
impl fmt::Display for AgentName {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if self.0.is_empty() {
            "An agent"
        } else {
            self.0
        })
    }
}

impl fmt::Debug for AgentName {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

/// How an agent is written in a stored or sent origin: `agent:<name>`, or `agent` without one.
impl From<AgentName> for String {
    fn from(name: AgentName) -> Self {
        match name.0 {
            "" => "agent".into(),
            name => format!("agent:{name}"),
        }
    }
}

impl AgentName {
    /// Reads what `String::from` wrote; `None` when the text is no agent. Before 0.4 the one agent
    /// with an origin of its own was stored as `franziska`.
    pub fn from_origin(text: &str) -> Option<Self> {
        match text {
            "agent" => Some(Self::default()),
            "franziska" => Some(Self::new("Franziska")),
            _ => text.strip_prefix("agent:").map(Self::new),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_kept_once_and_read_back() {
        let name = AgentName::new(" Fran\nziska ");
        assert_eq!(name.as_str(), "Franziska");
        assert!(std::ptr::eq(
            name.as_str(),
            AgentName::new("Franziska").as_str()
        ));
        assert_eq!(AgentName::new(&"x".repeat(90)).as_str().len(), MAX_CHARS);
        assert_eq!(AgentName::new(" ").to_string(), "An agent");
        for name in [name, AgentName::default()] {
            assert_eq!(AgentName::from_origin(&String::from(name)), Some(name));
        }
        assert_eq!(AgentName::from_origin("franziska"), Some(name));
        assert_eq!(AgentName::from_origin("user"), None);
    }
}
