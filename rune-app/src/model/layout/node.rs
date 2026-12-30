//! The split tree. Serialised by hand so that unknown fields and node types a newer
//! web version writes go back to the server unchanged.

use serde::{Deserialize, Serialize};

use super::SplitDir;

#[derive(Clone, Debug, PartialEq)]
pub enum LayoutNode {
    Leaf {
        group_id: String,
        extra: serde_json::Map<String, serde_json::Value>,
    },
    Split {
        dir: SplitDir,
        ratio: f64,
        a: Box<LayoutNode>,
        b: Box<LayoutNode>,
        extra: serde_json::Map<String, serde_json::Value>,
    },
    Other(serde_json::Value),
}

impl LayoutNode {
    pub fn leaf(group_id: impl Into<String>) -> Self {
        Self::Leaf {
            group_id: group_id.into(),
            extra: serde_json::Map::new(),
        }
    }
}

impl Serialize for LayoutNode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            LayoutNode::Leaf { group_id, extra } => {
                let mut map = serializer.serialize_map(Some(2 + extra.len()))?;
                map.serialize_entry("type", "leaf")?;
                map.serialize_entry("group_id", group_id)?;
                for (k, v) in extra {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
            LayoutNode::Split {
                dir,
                ratio,
                a,
                b,
                extra,
            } => {
                let mut map = serializer.serialize_map(Some(5 + extra.len()))?;
                map.serialize_entry("type", "split")?;
                map.serialize_entry("dir", dir)?;
                map.serialize_entry("ratio", ratio)?;
                map.serialize_entry("a", a)?;
                map.serialize_entry("b", b)?;
                for (k, v) in extra {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
            LayoutNode::Other(val) => val.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for LayoutNode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut val = serde_json::Value::deserialize(deserializer)?;
        let Some(obj) = val.as_object_mut() else {
            return Ok(LayoutNode::Other(val));
        };
        let node_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match node_type {
            "leaf" => {
                let group_id = obj
                    .remove("group_id")
                    .and_then(|v| serde_json::from_value::<String>(v).ok())
                    .ok_or_else(|| serde::de::Error::missing_field("group_id"))?;
                obj.remove("type");
                let extra = std::mem::take(obj);
                Ok(LayoutNode::Leaf { group_id, extra })
            }
            "split" => {
                let dir = obj
                    .remove("dir")
                    .and_then(|v| serde_json::from_value::<SplitDir>(v).ok())
                    .ok_or_else(|| serde::de::Error::missing_field("dir"))?;
                let ratio = obj
                    .remove("ratio")
                    .and_then(|v| v.as_f64())
                    .ok_or_else(|| serde::de::Error::missing_field("ratio"))?;
                let a = obj
                    .remove("a")
                    .map(|v| {
                        serde_json::from_value::<LayoutNode>(v).map_err(serde::de::Error::custom)
                    })
                    .transpose()?
                    .ok_or_else(|| serde::de::Error::missing_field("a"))?;
                let b = obj
                    .remove("b")
                    .map(|v| {
                        serde_json::from_value::<LayoutNode>(v).map_err(serde::de::Error::custom)
                    })
                    .transpose()?
                    .ok_or_else(|| serde::de::Error::missing_field("b"))?;
                obj.remove("type");
                let extra = std::mem::take(obj);
                Ok(LayoutNode::Split {
                    dir,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                    extra,
                })
            }
            _ => Ok(LayoutNode::Other(val)),
        }
    }
}
