//! Dynamically typed Unity TypeTree value tree and Unity common string table.

use anyhow::{Result, ensure};

/// Dynamically typed Unity object value tree decoded from a `TypeTree`.
#[derive(Debug, Clone)]
pub enum UnityValue {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    String(String),
    Bytes(Vec<u8>),
    Array(Vec<UnityValue>),
    Map(Vec<(String, UnityValue)>),
}

impl UnityValue {
    /// Looks up a named field inside a `Map` value.
    pub fn get(&self, key: &str) -> Option<&Self> {
        let Self::Map(entries) = self else {
            return None;
        };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Borrows the inner string if this value is `UnityValue::String`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Extracts an integer as `i64` from signed or unsigned numeric variants.
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::Int(v) => Some(v),
            Self::UInt(v) => i64::try_from(v).ok(),
            Self::Bool(b) => Some(i64::from(b)),
            _ => None,
        }
    }

    /// Extracts an integer as `u64` from unsigned or non-negative signed variants.
    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Self::UInt(v) => Some(v),
            Self::Int(v) => u64::try_from(v).ok(),
            Self::Bool(b) => Some(u64::from(b)),
            _ => None,
        }
    }

    /// Extracts a floating-point number as `f32`.
    pub fn as_f32(&self) -> Option<f32> {
        self.as_f64().map(|v| v as f32)
    }

    /// Extracts a floating-point number as `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Float(v) => Some(v),
            Self::Int(v) => Some(v as f64),
            Self::UInt(v) => Some(v as f64),
            _ => None,
        }
    }

    /// Borrows raw byte slice if this value is `UnityValue::Bytes`.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(b) => Some(b.as_slice()),
            _ => None,
        }
    }

    /// Borrows element slice if this value is `UnityValue::Array`.
    pub fn as_slice(&self) -> Option<&[Self]> {
        match self {
            Self::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    /// Reads `m_PathID` from a Unity `PPtr<T>` struct.
    pub fn pptr_path_id(&self) -> Option<i64> {
        self.get("m_PathID")?.as_i64()
    }

    /// Reads `(x, y, z)` from a Unity `Vector3f` struct.
    pub fn vec3(&self) -> Option<[f32; 3]> {
        Some([
            self.get("x")?.as_f32()?,
            self.get("y")?.as_f32()?,
            self.get("z")?.as_f32()?,
        ])
    }

    /// Reads `(x, y, z, w)` from a Unity `Quaternionf` struct.
    pub fn quat(&self) -> Option<[f32; 4]> {
        Some([
            self.get("x")?.as_f32()?,
            self.get("y")?.as_f32()?,
            self.get("z")?.as_f32()?,
            self.get("w")?.as_f32()?,
        ])
    }
}

/// Resolves a TypeTree string offset against Unity's common string table or local string buffer.
pub fn resolve_typetree_string(str_buf: &[u8], off: u32) -> Result<String> {
    if (off & 0x8000_0000) != 0 {
        let key = off & 0x7FFF_FFFF;
        if let Ok(idx) = COMMON_STRINGS.binary_search_by_key(&key, |&(k, _)| k) {
            return Ok(COMMON_STRINGS[idx].1.to_owned());
        }
        return Ok(format!("<common:{key}>"));
    }
    let start = off as usize;
    ensure!(start < str_buf.len(), "TypeTree string offset {start} out of range");
    let win = &str_buf[start..str_buf.len().min(start.saturating_add(256))];
    let rel_end = win.iter().position(|&b| b == 0).unwrap_or(win.len());
    Ok(String::from_utf8_lossy(&win[..rel_end]).into_owned())
}

const COMMON_STRINGS: &[(u32, &str)] = &[
    (0, "AABB"), (5, "AnimationClip"), (19, "AnimationCurve"), (34, "AnimationState"),
    (49, "Array"), (55, "Base"), (60, "BitField"), (69, "bitset"), (76, "bool"),
    (81, "char"), (86, "ColorRGBA"), (96, "Component"), (106, "data"), (111, "deque"),
    (117, "double"), (124, "dynamic_array"), (138, "FastPropertyName"), (155, "first"),
    (161, "float"), (167, "Font"), (172, "GameObject"), (183, "Generic Mono"),
    (196, "GradientNEW"), (208, "GUID"), (213, "GUIStyle"), (222, "int"), (226, "list"),
    (231, "long long"), (241, "map"), (245, "Matrix4x4f"), (256, "MdFour"),
    (263, "MonoBehaviour"), (277, "MonoScript"), (288, "m_ByteSize"), (299, "m_Curve"),
    (307, "m_EditorClassIdentifier"), (331, "m_EditorHideFlags"), (349, "m_Enabled"),
    (359, "m_ExtensionPtr"), (374, "m_GameObject"), (387, "m_Index"), (395, "m_IsArray"),
    (405, "m_IsStatic"), (416, "m_MetaFlag"), (427, "m_Name"), (434, "m_ObjectHideFlags"),
    (452, "m_PrefabInternal"), (469, "m_PrefabParentObject"), (490, "m_Script"),
    (499, "m_StaticEditorFlags"), (519, "m_Type"), (526, "m_Version"), (536, "Object"),
    (543, "pair"), (548, "PPtr<Component>"), (564, "PPtr<GameObject>"), (581, "PPtr<Material>"),
    (596, "PPtr<MonoBehaviour>"), (616, "PPtr<MonoScript>"), (633, "PPtr<Object>"),
    (646, "PPtr<Prefab>"), (659, "PPtr<Sprite>"), (672, "PPtr<TextAsset>"),
    (688, "PPtr<Texture>"), (702, "PPtr<Texture2D>"), (718, "PPtr<Transform>"),
    (734, "Prefab"), (741, "Quaternionf"), (753, "Rectf"), (759, "RectInt"),
    (767, "RectOffset"), (778, "second"), (785, "set"), (789, "short"), (795, "size"),
    (800, "SInt16"), (807, "SInt32"), (814, "SInt64"), (821, "SInt8"), (827, "staticvector"),
    (840, "string"), (847, "TextAsset"), (857, "TextMesh"), (866, "Texture"),
    (874, "Texture2D"), (884, "Transform"), (894, "TypelessData"), (907, "UInt16"),
    (914, "UInt32"), (921, "UInt64"), (928, "UInt8"), (934, "unsigned int"),
    (947, "unsigned long long"), (966, "unsigned short"), (981, "vector"),
    (988, "Vector2f"), (997, "Vector3f"), (1006, "Vector4f"),
    (1015, "m_ScriptingClassIdentifier"), (1042, "Gradient"), (1051, "Type*"),
    (1057, "int2_storage"), (1070, "int3_storage"), (1083, "BoundsInt"),
    (1093, "m_CorrespondingSourceObject"), (1121, "m_PrefabInstance"),
    (1138, "m_PrefabAsset"), (1152, "FileSize"), (1161, "Hash128"),
];
