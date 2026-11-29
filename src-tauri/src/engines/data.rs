//! Wbudowany silnik danych (bez zewnętrznych programów): JSON, YAML, TOML, CSV.

use super::*;
use anyhow::{Context, bail};
use serde_json::Value;

static SETS: &[ConversionSet] = &[
    set(&["json", "yaml", "toml"], &["json", "yaml", "toml"]),
    set(&["csv"], &["json", "yaml"]),
    set(&["json", "yaml"], &["csv"]),
];

pub struct DataEngine;

impl Engine for DataEngine {
    fn id(&self) -> &'static str {
        "builtin-data"
    }
    fn name(&self) -> &'static str {
        "Wbudowany (dane)"
    }
    fn homepage(&self) -> &'static str {
        ""
    }
    fn detect(&self) -> Option<PathBuf> {
        Some(PathBuf::from("builtin"))
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, _: &str, _: &str) -> u8 {
        // CSV <-> arkusze robi LibreOffice; tu wygrywamy tylko dla danych.
        85
    }

    fn plan(&self, _program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let req = req.clone();
        Ok(Plan::Native(Box::new(move || {
            let text = std::fs::read_to_string(&req.input)
                .with_context(|| format!("nie można odczytać {}", req.input.display()))?;
            let out = convert_text(&text, &req.from, &req.to)?;
            std::fs::write(&req.output, out)
                .with_context(|| format!("nie można zapisać {}", req.output.display()))?;
            Ok(())
        })))
    }
}

pub fn convert_text(text: &str, from: &str, to: &str) -> anyhow::Result<String> {
    let value: Value = match from {
        "json" => serde_json::from_str(text).context("niepoprawny JSON")?,
        "yaml" => serde_yaml::from_str(text).context("niepoprawny YAML")?,
        "toml" => toml::from_str(text).context("niepoprawny TOML")?,
        "csv" => csv_to_value(text)?,
        other => bail!("nieobsługiwany format wejściowy {other}"),
    };
    Ok(match to {
        "json" => serde_json::to_string_pretty(&value)? + "\n",
        "yaml" => serde_yaml::to_string(&value)?,
        "toml" => {
            if !value.is_object() {
                bail!("TOML wymaga obiektu na najwyższym poziomie");
            }
            toml::to_string_pretty(&value).context("tych danych nie da się zapisać jako TOML")?
        }
        "csv" => value_to_csv(&value)?,
        other => bail!("nieobsługiwany format wyjściowy {other}"),
    })
}

fn csv_to_value(text: &str) -> anyhow::Result<Value> {
    let mut rdr = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers = rdr.headers()?.clone();
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec = rec?;
        let mut obj = serde_json::Map::new();
        for (i, h) in headers.iter().enumerate() {
            obj.insert(
                h.to_string(),
                Value::String(rec.get(i).unwrap_or("").to_string()),
            );
        }
        rows.push(Value::Object(obj));
    }
    Ok(Value::Array(rows))
}

fn value_to_csv(value: &Value) -> anyhow::Result<String> {
    // Lista obiektów = wiersze. Pojedynczy obiekt = jeden wiersz, a lista
    // prostych wartości = jedna kolumna „wartość”.
    let wrap = |v: &Value| match v {
        Value::Object(_) => v.clone(),
        other => serde_json::json!({ "wartość": other }),
    };
    let rows: Vec<Value> = match value {
        Value::Array(items) => items.iter().map(wrap).collect(),
        other => vec![wrap(other)],
    };
    let mut headers: Vec<String> = Vec::new();
    for r in &rows {
        let obj = r.as_object().unwrap();
        for k in obj.keys() {
            if !headers.contains(k) {
                headers.push(k.clone());
            }
        }
    }
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(&headers)?;
    for r in &rows {
        let obj = r.as_object().unwrap();
        w.write_record(headers.iter().map(|h| match obj.get(h) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        }))?;
    }
    Ok(String::from_utf8(w.into_inner()?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_yaml_toml_roundtrip() {
        let json = r#"{"name":"Konvert","version":1,"tags":["a","b"]}"#;
        let yaml = convert_text(json, "json", "yaml").unwrap();
        assert!(yaml.contains("name: Konvert"));
        let toml = convert_text(&yaml, "yaml", "toml").unwrap();
        assert!(toml.contains("name = \"Konvert\""));
        let back: Value =
            serde_json::from_str(&convert_text(&toml, "toml", "json").unwrap()).unwrap();
        assert_eq!(back, serde_json::from_str::<Value>(json).unwrap());
    }

    #[test]
    fn csv_json_roundtrip() {
        let csv = "imie,miasto\nAnna,Kraków\nJan,\"Gdańsk, Pomorze\"\n";
        let json = convert_text(csv, "csv", "json").unwrap();
        assert!(json.contains("Gdańsk, Pomorze"));
        assert_eq!(convert_text(&json, "json", "csv").unwrap(), csv);
    }

    #[test]
    fn single_object_becomes_one_csv_row() {
        let csv = convert_text(r#"{"a":1,"b":"Łódź","c":{"x":true}}"#, "json", "csv").unwrap();
        assert_eq!(csv, "a,b,c\n1,Łódź,\"{\"\"x\"\":true}\"\n");
        let list = convert_text("[1,2]", "json", "csv").unwrap();
        assert_eq!(list, "wartość\n1\n2\n");
    }

    #[test]
    fn toml_rejects_array_root() {
        assert!(convert_text("[1,2]", "json", "toml").is_err());
    }
}
