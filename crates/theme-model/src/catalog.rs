use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{Map, Value};

pub static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../catalog/theme-catalog.json"))
        .expect("the bundled catalog is valid")
});

#[derive(Deserialize)]
pub struct Catalog {
    pub components: Map<String, Value>,
    pub enums: Map<String, Value>,
    pub objects: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum FieldType {
    Const { value: Value },
    Id,
    String { min: usize, max: usize },
    Integer { min: i64, max: i64 },
    Boolean,
    Color,
    Rect,
    Enum { of: String },
    Object { of: String },
    Array { of: String, min: usize, max: usize },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    #[serde(flatten)]
    pub ty: FieldType,
    #[serde(default)]
    pub required: bool,
    /// Node kinds that accept this property. Empty means every kind.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// Bindings this property works with. Empty means any.
    #[serde(default)]
    pub requires_bind: Vec<String>,
    /// A property that cannot appear beside this one.
    pub excludes: Option<String>,
}

impl Catalog {
    pub fn fields(&self, object: &str) -> impl Iterator<Item = (&str, Field)> {
        let fields = self.objects[object].as_object().expect("objects are maps");
        fields.iter().map(|(name, field)| {
            let field = Field::deserialize(field).expect("the bundled catalog is valid");
            (name.as_str(), field)
        })
    }

    pub fn is_focusable(&self, kind: &str) -> bool {
        self.components[kind]["focusable"] == true
    }

    pub fn required_by(&self, kind: &str) -> impl Iterator<Item = &str> {
        self.components[kind]["requires"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    pub fn allows(&self, of: &str, value: &Value) -> bool {
        match of {
            "component" => value
                .as_str()
                .is_some_and(|kind| self.components.contains_key(kind)),
            _ => self.enums[of]
                .as_array()
                .is_some_and(|values| values.contains(value)),
        }
    }
}
