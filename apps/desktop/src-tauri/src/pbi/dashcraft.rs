//! Read-only adapter for the pinned DashCraft inspect schema v1.
//! External JSON is untrusted metadata, never executed or used as an import plan.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_INSPECTION_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectionCounts {
    pub tables: u32,
    pub columns: u32,
    pub measures: u32,
    pub relationships: u32,
    pub reports: u32,
    pub pages: u32,
    pub visuals: u32,
    pub errors: u32,
    pub warnings: u32,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashcraftInspection {
    pub counts: InspectionCounts,
    pub format: String,
    pub local_model: bool,
    pub extra_models: usize,
}

pub fn parse_inspection(raw: &str) -> Result<DashcraftInspection, String> {
    if raw.len() > MAX_INSPECTION_BYTES {
        return Err("DashCraft inspection exceeds 8 MiB".into());
    }
    let doc: Value = serde_json::from_str(raw).map_err(|_| "Invalid DashCraft inspection JSON".to_string())?;
    if doc["schemaVersion"].as_u64() != Some(1) {
        return Err("Unsupported DashCraft inspection schema".into());
    }
    let format = doc["source"]["format"].as_str().ok_or("Missing inspection format")?;
    if !matches!(format, "pbip" | "pbix") {
        return Err("Only PBIP and PBIX inspection reports are supported".into());
    }
    let counts: InspectionCounts = serde_json::from_value(doc["counts"].clone())
        .map_err(|_| "Invalid inspection counts".to_string())?;
    let reports = doc["reports"].as_array().ok_or("Missing reports")?;
    let extras = doc["extraModels"].as_array().ok_or("Missing extra models")?;
    let diagnostics = doc["diagnostics"].as_array().ok_or("Missing diagnostics")?;
    if reports.len() != counts.reports as usize || diagnostics.len() < counts.errors as usize + counts.warnings as usize {
        return Err("Inconsistent inspection totals".into());
    }
    let local_model = doc["modelStatus"]["status"].as_str() == Some("local") && doc["model"].is_object();
    Ok(DashcraftInspection { counts, format: format.into(), local_model, extra_models: extras.len() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> Value {
        json!({"schemaVersion":1,"source":{"format":"pbip","path":"not trusted"},
            "modelStatus":{"status":"local"},"model":{"tables":[]},"extraModels":[],
            "reports":[{}],"diagnostics":[],
            "counts":{"tables":1,"columns":2,"measures":3,"relationships":0,"reports":1,
                      "pages":2,"visuals":4,"errors":0,"warnings":0}})
    }
    #[test]
    fn reads_counts_without_executing_contents() {
        let v = parse_inspection(&fixture().to_string()).unwrap();
        assert_eq!(v.counts.measures,3);
        assert!(v.local_model);
    }
    #[test]
    fn rejects_wrong_schema_and_inconsistent_totals() {
        let mut v=fixture();v["schemaVersion"]=json!(2);
        assert!(parse_inspection(&v.to_string()).is_err());
        let mut v=fixture();v["counts"]["reports"]=json!(9);
        assert!(parse_inspection(&v.to_string()).is_err());
        let mut v=fixture();v["counts"]["tables"]=json!(-1);
        assert!(parse_inspection(&v.to_string()).is_err());
        assert!(parse_inspection(&" ".repeat(MAX_INSPECTION_BYTES+1)).is_err());
    }
    #[test]
    fn reports_errors_without_claiming_success() {
        let mut v=fixture();v["counts"]["errors"]=json!(1);v["diagnostics"]=json!([{}]);
        assert_eq!(parse_inspection(&v.to_string()).unwrap().counts.errors,1);
    }
}
