use std::collections::HashMap;

use orbital_data::{DataRecord, DataValue};

use crate::pages::job_create::form_state::param_type_words;
use crate::server::{Script, ScriptParam};

/// Parameters in words, such as `bucket (text), max_width (whole number), dry_run (yes or
/// no, optional)`, or "None".
pub fn params_in_words(params: &[ScriptParam]) -> String {
    if params.is_empty() {
        return "None".to_string();
    }
    params
        .iter()
        .map(|param| {
            let ty = param.param_type.trim();
            let inner = ty
                .strip_prefix("Option<")
                .and_then(|t| t.strip_suffix('>'))
                .map(str::trim);
            let optional = inner.is_some() || !param.required;
            let words = param_type_words(inner.unwrap_or(ty)).to_lowercase();
            if optional {
                format!("{} ({words}, optional)", param.name)
            } else {
                format!("{} ({words})", param.name)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn script_to_record(script: Script) -> DataRecord {
    let name = script.name.clone();
    let params_summary = params_in_words(&script.params);
    let description = script
        .description
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| "\u{2014}".to_string());
    DataRecord::new(
        name.clone(),
        HashMap::from([
            ("name".into(), DataValue::Text(name)),
            ("signature".into(), DataValue::Text(script.signature)),
            ("description".into(), DataValue::Text(description)),
            ("params_summary".into(), DataValue::Text(params_summary)),
            // One job name per line; the Used by cell turns each into a link.
            ("used_by".into(), DataValue::Text(script.used_by.join("\n"))),
        ]),
    )
}

#[cfg(test)]
mod tests {
    use super::params_in_words;
    use crate::server::ScriptParam;

    fn param(name: &str, ty: &str, required: bool) -> ScriptParam {
        ScriptParam {
            name: name.into(),
            param_type: ty.into(),
            default: None,
            required,
            bind: None,
        }
    }

    #[test]
    fn params_read_in_words_with_optional_marked() {
        let params = [
            param("bucket", "String", true),
            param("max_width", "i64", true),
            param("dry_run", "Option<bool>", true),
        ];
        assert_eq!(
            params_in_words(&params),
            "bucket (text), max_width (whole number), dry_run (yes or no, optional)"
        );
    }

    #[test]
    fn no_params_reads_none() {
        assert_eq!(params_in_words(&[]), "None");
        assert_eq!(
            params_in_words(&[param("count", "u32", false)]),
            "count (whole number, optional)"
        );
    }
}
