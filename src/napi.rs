use napi::{
    JsValue, Status, ValueType,
    bindgen_prelude::{FromNapiValue, Object, Unknown, ValidateNapiValue, sys},
};
use napi_derive::napi;

// Source map output using the standard ignoreList field.
// See <https://tc39.es/ecma426/#sec-source-map-format>.
//
// ```
// export interface ExistingRawSourceMap {
//  file?: string;
//  mappings: string;
//  names: string[];
//  sourceRoot?: string;
//  sources: (string | null)[];
//  sourcesContent?: string[];
//  version: number;
//  ignoreList?: number[];
//  scopes?: (string | null)[];
//  ranges?: string[];
// }
// ```
#[napi(object, object_from_js = false)]
pub struct SourceMap {
    pub file: Option<String>,
    pub mappings: String,
    pub names: Vec<String>,
    pub source_root: Option<String>,
    #[napi(ts_type = "Array<string | null>")]
    pub sources: Vec<Option<String>>,
    pub sources_content: Option<Vec<String>>,
    pub version: u8,
    #[napi(js_name = "ignoreList")]
    pub ignore_list: Option<Vec<u32>>,
    /// Encoded original scopes, one entry per source (ECMA-426 Scopes proposal).
    #[napi(ts_type = "Array<string | null>")]
    pub scopes: Option<Vec<Option<String>>>,
    /// Encoded generated ranges, one entry per segment (ECMA-426 Scopes proposal).
    pub ranges: Option<Vec<String>>,
}

// `SourceMap` and `crate::JSONSourceMap` read JS objects by hand so that `scopes` and `ranges` of
// an unexpected shape are ignored, as `crate::SourceMap::from_json_string` does, instead of
// failing the whole source map. For example, webpack emits `scopes` as a single string, following
// an earlier draft. The other fields are read as the derived implementation would.

impl FromNapiValue for SourceMap {
    unsafe fn from_napi_value(env: sys::napi_env, value: sys::napi_value) -> napi::Result<Self> {
        // SAFETY: the caller guarantees that `env` and `value` are valid.
        let object =
            Fields { object: unsafe { Object::from_napi_value(env, value) }?, name: "SourceMap" };
        Ok(Self {
            file: object.optional("file")?,
            mappings: object.required("mappings")?,
            names: object.required("names")?,
            source_root: object.optional("sourceRoot")?,
            sources: object.required("sources")?,
            sources_content: object.optional("sourcesContent")?,
            version: object.required("version")?,
            ignore_list: object.optional("ignoreList")?,
            scopes: object.scopes()?,
            ranges: object.ranges()?,
        })
    }
}

impl ValidateNapiValue for SourceMap {}

impl FromNapiValue for crate::JSONSourceMap {
    unsafe fn from_napi_value(env: sys::napi_env, value: sys::napi_value) -> napi::Result<Self> {
        // SAFETY: the caller guarantees that `env` and `value` are valid.
        let object = Fields {
            object: unsafe { Object::from_napi_value(env, value) }?,
            name: "JSONSourceMap",
        };
        Ok(Self {
            version: object.required("version")?,
            file: object.optional("file")?,
            mappings: object.required("mappings")?,
            source_root: object.optional("sourceRoot")?,
            sources: object.required("sources")?,
            sources_content: object.optional("sourcesContent")?,
            names: object.required("names")?,
            debug_id: object.optional("debugId")?,
            ignore_list: object.optional("ignoreList")?,
            scopes: object.scopes()?,
            ranges: object.ranges()?,
        })
    }
}

impl ValidateNapiValue for crate::JSONSourceMap {}

/// The fields of a JS object, read as the `name` struct.
struct Fields<'env> {
    object: Object<'env>,
    name: &'static str,
}

impl Fields<'_> {
    /// Read an optional field: `undefined` is `None`, any other value must convert to `T`.
    fn optional<T: FromNapiValue>(&self, field: &str) -> napi::Result<Option<T>> {
        self.object.get(field).map_err(|mut error| {
            error.reason = format!("{} on {}.{field}", error.reason, self.name);
            error
        })
    }

    fn required<T: FromNapiValue>(&self, field: &str) -> napi::Result<T> {
        self.optional(field)?
            .ok_or_else(|| napi::Error::new(Status::InvalidArg, format!("Missing field `{field}`")))
    }

    fn scopes(&self) -> napi::Result<Option<Vec<Option<String>>>> {
        Ok(self.optional("scopes")?.map(lenient_scopes).transpose()?.flatten())
    }

    fn ranges(&self) -> napi::Result<Option<Vec<String>>> {
        Ok(self.optional("ranges")?.map(lenient_ranges).transpose()?.flatten())
    }
}

/// A list of strings or nulls, where an entry of any other type is `None`. A value of any other
/// shape is ignored.
fn lenient_scopes(value: Unknown<'_>) -> napi::Result<Option<Vec<Option<String>>>> {
    let Some(entries) = array_entries(value)? else { return Ok(None) };
    entries.into_iter().map(lenient_string).collect::<napi::Result<_>>().map(Some)
}

/// A list of strings, where an entry of any other type is an empty string. A single string, as
/// in earlier drafts, is one segment. A value of any other shape is ignored.
fn lenient_ranges(value: Unknown<'_>) -> napi::Result<Option<Vec<String>>> {
    if let Some(segment) = lenient_string(value)? {
        return Ok(Some(vec![segment]));
    }
    let Some(entries) = array_entries(value)? else { return Ok(None) };
    entries
        .into_iter()
        .map(|entry| lenient_string(entry).map(Option::unwrap_or_default))
        .collect::<napi::Result<_>>()
        .map(Some)
}

fn array_entries(value: Unknown<'_>) -> napi::Result<Option<Vec<Unknown<'_>>>> {
    if !value.is_array()? {
        return Ok(None);
    }
    Vec::from_unknown(value).map(Some)
}

fn lenient_string(value: Unknown<'_>) -> napi::Result<Option<String>> {
    if value.get_type()? != ValueType::String {
        return Ok(None);
    }
    String::from_unknown(value).map(Some)
}

impl From<crate::SourceMap<'_>> for SourceMap {
    fn from(source_map: crate::SourceMap<'_>) -> Self {
        let json = source_map.to_json();
        Self {
            file: json.file,
            mappings: json.mappings,
            names: json.names,
            source_root: json.source_root,
            sources: json.sources,
            sources_content: json
                .sources_content
                .map(|content| content.into_iter().map(Option::unwrap_or_default).collect()),
            version: 3,
            ignore_list: json.ignore_list,
            scopes: json.scopes,
            ranges: json.ranges,
        }
    }
}

impl From<crate::OwnedSourceMap> for SourceMap {
    #[inline]
    fn from(source_map: crate::OwnedSourceMap) -> Self {
        Self::from(source_map.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::SourceMap;

    #[test]
    fn from_source_map() {
        let mut inner = crate::SourceMap::new(
            Some("out.js".into()),
            vec!["n0".into()],
            Some("root".into()),
            vec![Some("a.js".into())],
            vec![Some("content".into())],
            vec![].into_boxed_slice(),
            None,
        );
        inner.set_ignore_list(vec![0]);

        let napi: SourceMap = inner.into();
        assert_eq!(napi.version, 3);
        assert_eq!(napi.file.as_deref(), Some("out.js"));
        assert_eq!(napi.source_root.as_deref(), Some("root"));
        assert_eq!(napi.names, vec!["n0".to_string()]);
        assert_eq!(napi.sources, vec![Some("a.js".to_string())]);
        assert_eq!(napi.sources_content, Some(vec!["content".to_string()]));
        assert_eq!(napi.ignore_list, Some(vec![0]));
    }

    #[test]
    fn null_source_content_becomes_empty_string() {
        // `sourcesContent` entries that are `null` map to an empty string,
        // because the napi shape uses `Vec<String>` (no inner `Option`).
        let inner = crate::SourceMap::new(
            None,
            vec![],
            None,
            vec![Some("a.js".into()), Some("b.js".into())],
            vec![Some("x".into()), None],
            vec![].into_boxed_slice(),
            None,
        );
        let napi: SourceMap = inner.into();
        assert_eq!(napi.sources_content, Some(vec!["x".to_string(), String::new()]));
    }

    #[test]
    fn from_owned_source_map() {
        let owned = crate::OwnedSourceMap::from_json_string(
            r#"{"version":3,"sources":["a.js"],"mappings":"","x_google_ignoreList":[0]}"#,
        )
        .unwrap();
        let napi: SourceMap = owned.into();
        assert_eq!(napi.version, 3);
        assert_eq!(napi.sources, [Some("a.js".to_string())]);
        assert_eq!(napi.sources_content, None);
        assert_eq!(napi.ignore_list, Some(vec![0]));
    }
}
