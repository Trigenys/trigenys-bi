use crate::engine::DuckDbStore;
use crate::pbi::{
    m_loader, map_pbi_visual_type, parse_legacy_report_json, parse_tmsl_model_json, split_query_ref,
    tmdl, PbiCondFormatRuleMeta, PbiCondFormatStopMeta, PbiConditionalFormatMeta, PbiFilterMeta,
    PbiPageMeta, PbiPowerQueryScript, PbiProjectSummary, PbiReportFilterMeta, PbiVisualMeta,
};
use serde_json::Value as JsonValue;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub fn open_pbip_project(input_path: &Path, db: Option<&DuckDbStore>) -> Result<PbiProjectSummary, String> {
    open_pbip_report(input_path, db, None)
}

/// Read-only report selection uses the same discovery as the importer.
pub fn list_pbip_reports(input_path: &Path) -> Result<Vec<String>, String> {
    let (file, root, name, json) = pbip_context(input_path)?;
    let _ = file;
    let (reports, _) = discover_pbip_folders(&root, &name, &json)?;
    reports.iter().map(|p| report_key(&root, p)).collect()
}

fn pbip_context(input_path: &Path) -> Result<(PathBuf, PathBuf, String, JsonValue), String> {
    let file = resolve_pbip_file(input_path)?.canonicalize().map_err(|e| e.to_string())?;
    let root = file.parent().ok_or("Missing PBIP parent")?.to_path_buf();
    let name = file.file_stem().and_then(|s| s.to_str()).unwrap_or("Power BI").to_string();
    let json = serde_json::from_str(&fs::read_to_string(&file).map_err(|e| e.to_string())?)
        .map_err(|_| "Invalid PBIP manifest".to_string())?;
    Ok((file, root, name, json))
}

fn report_key(root: &Path, report: &Path) -> Result<String, String> {
    report.strip_prefix(root).map_err(|_| "Report outside project root".to_string())?
        .to_str().map(str::to_owned).ok_or("Invalid report name".into())
}

pub fn open_pbip_report(input_path: &Path, db: Option<&DuckDbStore>, selected_report: Option<&str>) -> Result<PbiProjectSummary, String> {
    let (_file, root, project_name, pbip_json) = pbip_context(input_path)?;
    let root_dir = root.as_path();
    let (report_dirs, semantic_dir) = discover_pbip_folders(root_dir, &project_name, &pbip_json)?;
    let report_dir = match selected_report {
        Some(key) => Some(report_dirs.iter().find(|p| report_key(root_dir, p).as_deref() == Ok(key))
            .ok_or("Selected report no longer exists in this project")?.clone()),
        None if report_dirs.len() > 1 => return Err("Multiple reports found; explicitly select one before opening".into()),
        None => report_dirs.first().cloned(),
    };

    let mut tables = Vec::new();
    let mut relationships = Vec::new();
    let mut pages = Vec::new();
    let mut active_page_id = None;
    let mut report_filters = Vec::new();
    let mut power_query_scripts = Vec::new();
    let mut warnings = Vec::new();
    let mut roles = Vec::new();
    let mut functions = Vec::new();

    if let Some(sem_dir) = &semantic_dir {
        let def_dir = sem_dir.join("definition");
        let tables_dir = def_dir.join("tables");
        if tables_dir.is_dir() {
            for entry in WalkDir::new(&tables_dir).max_depth(2).into_iter().flatten() {
                if entry.path().extension().and_then(|s| s.to_str()) == Some("tmdl") {
                    if let Ok(content) = fs::read_to_string(entry.path()) {
                        match tmdl::parse_table_tmdl(&content) {
                            Ok(tbl) => {
                                for p in &tbl.partitions {
                                    if p.source_type.eq_ignore_ascii_case("m")
                                        && !p.expression.is_empty()
                                    {
                                        power_query_scripts.push(PbiPowerQueryScript {
                                            name: tbl.name.clone(),
                                            script: p.expression.clone(),
                                        });
                                    }
                                }
                                if !tbl.name.starts_with("DateTableTemplate_")
                                    && !tbl.name.starts_with("LocalDateTable_")
                                {
                                    tables.push(tbl);
                                }
                            }
                            Err(err) => warnings.push(format!(
                                "TMDL '{}': {}",
                                entry.path().file_name().and_then(|s| s.to_str()).unwrap_or(""),
                                err
                            )),
                        }
                    }
                }
            }
            let rels_file = def_dir.join("relationships.tmdl");
            if rels_file.is_file() {
                if let Ok(rel_content) = fs::read_to_string(&rels_file) {
                    relationships = tmdl::parse_relationships_tmdl(&rel_content)
                        .into_iter()
                        .filter(|r| {
                            !r.from_table.starts_with("LocalDateTable_")
                                && !r.to_table.starts_with("LocalDateTable_")
                                && !r.from_table.starts_with("DateTableTemplate_")
                                && !r.to_table.starts_with("DateTableTemplate_")
                        })
                        .collect();
                }
            }
            // v0.12 Frente A2 (RLS): standard Power BI TMDL, `definition/roles/*.tmdl`.
            let roles_dir = def_dir.join("roles");
            if roles_dir.is_dir() {
                for entry in WalkDir::new(&roles_dir).max_depth(1).into_iter().flatten() {
                    if entry.path().extension().and_then(|s| s.to_str()) == Some("tmdl") {
                        if let Ok(content) = fs::read_to_string(entry.path()) {
                            match tmdl::parse_role_tmdl(&content) {
                                Some(role) => roles.push(role),
                                None => warnings.push(format!(
                                    "TMDL de papel '{}' sem declaração 'role'.",
                                    entry.path().file_name().and_then(|s| s.to_str()).unwrap_or("")
                                )),
                            }
                        }
                    }
                }
            }
            // v0.13 Frente B: UDF library TMDL round-trip.
            let functions_file = def_dir.join("functions.tmdl");
            if functions_file.is_file() {
                if let Ok(content) = fs::read_to_string(&functions_file) {
                    functions = tmdl::parse_functions_tmdl(&content);
                }
            }
        } else {
            let model_bim = sem_dir.join("model.bim");
            if model_bim.is_file() {
                let bim_raw = fs::read_to_string(&model_bim)
                    .map_err(|e| format!("Erro ao ler model.bim: {}", e))?;
                let (t, r) = parse_tmsl_model_json(&bim_raw)?;
                tables = t;
                relationships = r;
            } else {
                warnings.push("Pasta SemanticModel encontrada sem definition/tables/*.tmdl ou model.bim.".to_string());
            }
        }
    } else {
        warnings.push("Pasta .SemanticModel não encontrada ao lado do arquivo .pbip.".to_string());
    }

    if let Some(rep_dir) = &report_dir {
        let pbir_pages_dir = rep_dir.join("definition").join("pages");
        if pbir_pages_dir.is_dir() {
            let pbir_pages_dir = canonical_member(root_dir, &pbir_pages_dir, true)?;
            let report_json = rep_dir.join("definition/report.json");
            if report_json.exists() {
                let report = fs::read_to_string(&report_json).ok()
                    .and_then(|raw| serde_json::from_str::<JsonValue>(&raw).ok());
                if let Some(report) = report {
                    report_filters = extract_pbir_report_filters(&report, &mut warnings);
                } else {
                    warnings.push("PBIR: report filter metadata could not be read; report filters not imported.".into());
                }
            }
            (pages, active_page_id) = parse_pbir_pages(&pbir_pages_dir, &mut warnings)?;
        } else {
            let legacy_report = rep_dir.join("report.json");
            if legacy_report.is_file() {
                let raw = fs::read_to_string(&legacy_report)
                    .map_err(|e| format!("Erro ao ler report.json: {}", e))?;
                pages = parse_legacy_report_json(&raw)?;
            } else {
                warnings.push("Pasta .Report encontrada sem definition/pages ou report.json.".to_string());
            }
        }
    } else {
        warnings.push("Pasta .Report não encontrada ao lado do arquivo .pbip.".to_string());
    }

    let loaded_tables = if let Some(store) = db {
        m_loader::materialize_pbip_tables(&tables, root_dir, store, &mut warnings)
    } else {
        Vec::new()
    };

    Ok(PbiProjectSummary {
        report_filters,
        source_type: "pbip".to_string(),
        project_name,
        root_path: root_dir.to_string_lossy().to_string(),
        tables,
        relationships,
        pages,
        active_page_id,
        power_query_scripts,
        loaded_tables,
        warnings,
        roles,
        functions,
    })
}

fn resolve_pbip_file(path: &Path) -> Result<PathBuf, String> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if path.is_dir() {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("pbip") {
                    return Ok(p);
                }
            }
        }
    }
    Err(format!("Nenhum arquivo .pbip encontrado em '{}'", path.display()))
}

// Artifact paths are resolved only within the selected project's canonical root.
// This is an artifact boundary, not a sandbox for the later legacy data loader.
fn project_artifact(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = Path::new(rel);
    if rel.as_os_str().is_empty() || !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Err("Invalid project artifact path".into());
    }
    let dir = root.join(rel).canonicalize().map_err(|_| "Missing project artifact directory")?;
    if !dir.starts_with(root) || !dir.is_dir() {
        return Err("Project artifact outside root or not a directory".into());
    }
    Ok(dir)
}

fn report_binding(root: &Path, report: &Path) -> Result<Option<PathBuf>, String> {
    let file = report.join("definition.pbir");
    if !file.exists() { return Ok(None); }
    let file = file.canonicalize().map_err(|e| e.to_string())?;
    if !file.starts_with(root) { return Err("Report definition outside project root".into()); }
    let json: JsonValue = serde_json::from_str(&fs::read_to_string(file).map_err(|e| e.to_string())?)
        .map_err(|_| "Invalid report definition".to_string())?;
    let Some(path) = json.pointer("/datasetReference/byPath/path").and_then(JsonValue::as_str) else {
        return Ok(None);
    };
    if Path::new(path).is_absolute() { return Err("Absolute semantic model reference".into()); }
    let target = report.join(path).canonicalize().map_err(|_| "Missing report semantic model")?;
    if !target.starts_with(root) || !target.is_dir() {
        return Err("Report semantic model outside project root".into());
    }
    Ok(Some(target))
}

fn discover_pbip_folders(
    root_dir: &Path,
    project_name: &str,
    pbip_json: &JsonValue,
) -> Result<(Vec<PathBuf>, Option<PathBuf>), String> {
    let mut reports = Vec::new();
    let mut models = Vec::new();
    let push_unique = |list: &mut Vec<PathBuf>, p: PathBuf| {
        if !list.contains(&p) { list.push(p); }
    };
    if let Some(artifacts) = pbip_json.get("artifacts").and_then(|v| v.as_array()) {
        for art in artifacts {
            if let Some(rp) = art.pointer("/report/path").and_then(JsonValue::as_str) {
                // A model-only PBIP may declare a report directory not present on disk.
                // Keep path validation strict even when the optional directory is missing.
                let rel = Path::new(rp);
                if rel.as_os_str().is_empty() || !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
                    return Err("Invalid project artifact path".into());
                }
                let candidate = root_dir.join(rel);
                match fs::symlink_metadata(&candidate) {
                    Ok(_) => push_unique(&mut reports, project_artifact(root_dir, rp)?),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
                    Err(e) => return Err(format!("Cannot inspect report artifact: {e}")),
                }
            }
            if let Some(sp) = art.pointer("/semanticModel/path").and_then(JsonValue::as_str) {
                push_unique(&mut models, project_artifact(root_dir, sp)?);
            }
        }
    }
    let mut siblings: Vec<_> = fs::read_dir(root_dir).map_err(|e| e.to_string())?
        .filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    siblings.sort();
    // Prefer a model explicitly declared or bound to a manifest report. Never
    // silently select between distinct bound models.
    for report in &reports {
        if let Some(model) = report_binding(root_dir, report)? { push_unique(&mut models, model); }
    }
    if models.is_empty() {
        for suffix in ["SemanticModel", "Dataset"] {
            let name = format!("{project_name}.{suffix}");
            if root_dir.join(&name).is_dir() { push_unique(&mut models, project_artifact(root_dir, &name)?); }
        }
        if models.is_empty() {
            for p in &siblings {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.ends_with(".SemanticModel") || name.ends_with(".Dataset") {
                    push_unique(&mut models, project_artifact(root_dir, name)?);
                }
            }
        }
    }
    if models.len() > 1 { return Err("Multiple semantic models are not supported; select a single-model project".into()); }
    let model = models.pop();
    if reports.is_empty() {
        let name = format!("{project_name}.Report");
        if root_dir.join(&name).is_dir() { push_unique(&mut reports, project_artifact(root_dir, &name)?); }
    }
    // A standard PBIP may declare only its primary report. Discover sibling
    // reports only when explicitly bound to the same resolved semantic model.
    for p in &siblings {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.ends_with(".Report") { continue; }
        let Ok(report) = project_artifact(root_dir, name) else { continue; };
        if reports.contains(&report) { continue; }
        if let Ok(Some(binding)) = report_binding(root_dir, &report) {
            if model.as_ref() == Some(&binding) { push_unique(&mut reports, report); }
        }
    }
    if reports.is_empty() {
        let candidates: Vec<_> = siblings.iter().filter_map(|p| {
            let name = p.file_name()?.to_str()?;
            if !name.ends_with(".Report") { return None; }
            project_artifact(root_dir, name).ok()
        }).collect();
        if candidates.len() > 1 { return Err("Ambiguous unbound reports in project".into()); }
        reports = candidates;
    }
    if reports.len() > 1 {
        for report in &reports {
            if report_binding(root_dir, report)?.as_ref() != model.as_ref() || model.is_none() {
                return Err("Cannot verify all reports use the same local semantic model".into());
            }
        }
    }
    Ok((reports, model))
}

// Resolve parsed report metadata within its authorized artifact. The logical
// page order is never interpreted as a filesystem path.
fn canonical_member(root: &Path, path: &Path, directory: bool) -> Result<PathBuf, String> {
    let canonical = path.canonicalize().map_err(|e| format!("Cannot resolve report metadata: {e}"))?;
    if !canonical.starts_with(root) || (directory && !canonical.is_dir()) || (!directory && !canonical.is_file()) {
        return Err("PBIR: metadata outside authorized report root or wrong file type".into());
    }
    Ok(canonical)
}

fn parse_pbir_pages(pages_dir: &Path, warnings: &mut Vec<String>) -> Result<(Vec<PbiPageMeta>, Option<String>), String> {
    let mut pages = Vec::new();
    let pages_root = pages_dir.canonicalize().map_err(|e| e.to_string())?;
    let pages_dir = pages_root.as_path();
    let entries = fs::read_dir(pages_dir).map_err(|e| format!("Cannot read PBIR pages: {e}"))?;

    let mut page_dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    page_dirs.sort();

    for pdir in page_dirs {
        let pdir = canonical_member(pages_dir, &pdir, true)?;
        let page_json_path = pdir.join("page.json");
        if !page_json_path.is_file() {
            continue;
        }
        let page_json_path = canonical_member(pages_dir, &page_json_path, false)?;
        let Ok(raw) = fs::read_to_string(&page_json_path) else {
            continue;
        };
        let Ok(pj) = serde_json::from_str::<JsonValue>(&raw) else {
            continue;
        };

        let id = pj
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| {
                pdir.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("page")
                    .to_string()
            });
        let name = pj
            .get("displayName")
            .and_then(|v| v.as_str())
            .unwrap_or(&id)
            .to_string();
        let width = pj.get("width").and_then(|v| v.as_f64()).unwrap_or(1280.0);
        let height = pj.get("height").and_then(|v| v.as_f64()).unwrap_or(720.0);
        let page_filters = extract_pbir_filters(&pj);

        let mut visuals = Vec::new();
        let mut omitted = std::collections::BTreeMap::<&'static str, usize>::new();
        let visuals_dir = pdir.join("visuals");
        if visuals_dir.is_dir() {
            let visuals_dir = canonical_member(pages_dir, &visuals_dir, true)?;
            if let Ok(v_entries) = fs::read_dir(&visuals_dir) {
                let mut v_dirs: Vec<PathBuf> = v_entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                v_dirs.sort();

                for (v_idx, vdir) in v_dirs.into_iter().enumerate() {
                    let vdir = canonical_member(pages_dir, &vdir, true)?;
                    let vj_path = vdir.join("visual.json");
                    if !vj_path.is_file() { continue; }
                    let vj_path = canonical_member(pages_dir, &vj_path, false)?;
                    if let Ok(vraw) = fs::read_to_string(&vj_path) {
                        if let Ok(vj) = serde_json::from_str::<JsonValue>(&vraw) {
                            if let Some(vmeta) = parse_pbir_visual_json(&vj, &id, v_idx) {
                                visuals.push(vmeta);
                            } else {
                                let kind = match vj.pointer("/visual/visualType").and_then(JsonValue::as_str).map(str::to_ascii_lowercase).as_deref() {
                                    Some("shape" | "basicshape") => "shape",
                                    Some("image") => "image",
                                    _ => "other",
                                };
                                *omitted.entry(kind).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }

        // The first arrow implementation is limited to non-overlapping
        // decorations: the existing chart renderer does not preserve general
        // PBIR stacking. Use the same geometry clamps as the import mapper.
        let overlaps = |a: &PbiVisualMeta, b: &PbiVisualMeta| {
            let size = |v: &PbiVisualMeta| {
                let (min_w, min_h) = match v.visual_type.as_str() {
                    "rectangle" | "arrow" => (1.0_f64, 1.0_f64),
                    "action-button" => (40.0, 32.0),
                    _ => (120.0, 70.0),
                };
                (v.w.round().max(min_w), v.h.round().max(min_h))
            };
            let (aw, ah) = size(a);
            let (bw, bh) = size(b);
            let (ax, ay, bx, by) = (a.x.round(), a.y.round(), b.x.round(), b.y.round());
            ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
        };
        let rejected: std::collections::BTreeSet<_> = visuals.iter().enumerate()
            .filter(|(i, v)| v.visual_type == "arrow" && visuals.iter().enumerate()
                .any(|(j, other)| i != &j && overlaps(v, other)))
            .map(|(i, _)| i).collect();
        if !rejected.is_empty() {
            *omitted.entry("shape").or_default() += rejected.len();
            visuals = visuals.into_iter().enumerate()
                .filter_map(|(i,v)| (!rejected.contains(&i)).then_some(v)).collect();
        }
        for (kind, count) in omitted {
            warnings.push(format!("PBIR: page {id}: {count} omitted visual record(s) ({kind}); not imported."));
        }
        pages.push(PbiPageMeta {
            id,
            name,
            width,
            height,
            visuals,
            is_hidden: pj.get("visibility").and_then(JsonValue::as_str) == Some("HiddenInViewMode"),
            is_tooltip: pj.get("type").and_then(JsonValue::as_str) == Some("Tooltip")
                || pj.pointer("/pageBinding/type").and_then(JsonValue::as_str) == Some("Tooltip"),
            filters: page_filters,
        });
    }

    // Page identities must be unique before ordering or mapping the active page.
    let mut ids = std::collections::HashSet::new();
    if pages.iter().any(|page| page.id.is_empty() || !ids.insert(page.id.clone())) {
        return Err("PBIR: duplicate or empty page identity".into());
    }
    let active = apply_page_navigation(pages_dir, &mut pages, warnings)?;
    Ok((pages, active))
}

/// The metadata contains logical page IDs, not filesystem paths. Invalid or
/// incomplete order entries cannot suppress a readable page.
fn apply_page_navigation(pages_dir: &Path, pages: &mut [PbiPageMeta], warnings: &mut Vec<String>) -> Result<Option<String>, String> {
    use std::io::Read;
    const MAX_NAVIGATION_BYTES: u64 = 1024 * 1024;
    let metadata_path = pages_dir.join("pages.json");
    let metadata = match fs::symlink_metadata(&metadata_path) {
        Ok(_) => {
            let file = fs::File::open(canonical_member(pages_dir, &metadata_path, false)?).map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            file.take(MAX_NAVIGATION_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            if bytes.len() > MAX_NAVIGATION_BYTES as usize {
                return Err("PBIR: page navigation metadata exceeds size limit".into());
            }
            match serde_json::from_slice::<JsonValue>(&bytes) {
                Ok(value) if value.is_object() => Some(value),
                _ => { warnings.push("PBIR: invalid pages.json; default page order retained.".into()); None }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Cannot read PBIR navigation metadata: {e}")),
    };
    if let Some(metadata) = metadata {
        let known: std::collections::HashSet<_> = pages.iter().map(|p| p.id.clone()).collect();
        let mut ranks = std::collections::HashMap::new();
        if let Some(order) = metadata.get("pageOrder").and_then(JsonValue::as_array) {
            let mut ignored = 0;
            for (rank, value) in order.iter().enumerate() {
                match value.as_str() {
                    Some(id) if known.contains(id) && !ranks.contains_key(id) => { ranks.insert(id.to_owned(), rank); }
                    _ => ignored += 1,
                }
            }
            if ignored > 0 {
                warnings.push(format!("PBIR: {ignored} unknown, duplicate or invalid pageOrder entries ignored."));
            }
            if ranks.len() != pages.len() {
                warnings.push("PBIR: unlisted pages appended in deterministic order.".into());
            }
            // Stable sort preserves the directory order of unlisted pages.
            pages.sort_by_key(|p| ranks.get(&p.id).copied().unwrap_or(usize::MAX));
        } else if metadata.get("pageOrder").is_some() {
            warnings.push("PBIR: invalid pageOrder; default page order retained.".into());
        }
        if let Some(active) = metadata.get("activePageName") {
            if let Some(id) = active.as_str().filter(|id| known.contains(*id)) {
                return Ok(Some(id.to_owned()));
            }
            // Empty activePageName is valid for an empty report.
            if !pages.is_empty() || active.as_str() != Some("") {
                warnings.push("PBIR: unknown or invalid activePageName; default page selected.".into());
            }
        }
    }
    Ok(pages.iter().find(|p| !p.is_hidden && !p.is_tooltip).or_else(|| pages.first()).map(|p| p.id.clone()))
}

/// Narrow import contract: an opaque, solid, axis-aligned rectangle on the
/// background layer. Unsupported styles remain explicit omissions.
pub(crate) fn valid_rectangle_geometry(x: f64, y: f64, w: f64, h: f64) -> bool {
    [x,y,w,h].iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 100_000.0 && v.fract() == 0.0)
        && w > 0.0 && h > 0.0
}
pub(crate) fn valid_rectangle_color(color: &str) -> bool {
    color.len() == 7 && color.starts_with('#') && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}
fn background_rectangle_fill(vj: &JsonValue, visual: &JsonValue) -> Option<String> {
    let objects = visual.get("objects")?.as_object()?;
    if objects.len() != 3 || !["shape","fill","outline"].iter().all(|k| objects.contains_key(*k))
        || visual.get("query").is_some() || vj.get("filterConfig").is_some()
        || vj.get("parentGroupName").is_some() { return None; }
    let literal = |path: &str| visual.pointer(path).and_then(JsonValue::as_str);
    if literal("/objects/shape/0/properties/tileShape/expr/Literal/Value") != Some("'rectangle'")
        || literal("/objects/fill/0/properties/show/expr/Literal/Value") != Some("true")
        || literal("/objects/fill/0/properties/transparency/expr/Literal/Value") != Some("0D")
        || literal("/objects/outline/0/properties/show/expr/Literal/Value") != Some("false") {
        return None;
    }
    for (key, count) in [("shape",1),("fill",3),("outline",1)] {
        let arr = objects.get(key)?.as_array()?;
        if arr.len() != 1 || arr[0].get("selector").is_some()
            || arr[0].get("properties")?.as_object()?.len() != count { return None; }
    }
    let containers = visual.get("visualContainerObjects")?.as_object()?;
    if containers.len() != 3 { return None; }
    for key in ["title","background","border"] {
        let arr = containers.get(key)?.as_array()?;
        if arr.len() != 1 || arr[0].get("selector").is_some()
            || arr[0].pointer("/properties/show/expr/Literal/Value")?.as_str()? != "false" { return None; }
    }
    let pos = vj.get("position")?;
    if pos.get("z")?.as_f64()? != 0.0 || pos.get("rotation").is_some()
        || !valid_rectangle_geometry(pos.get("x")?.as_f64()?, pos.get("y")?.as_f64()?,
            pos.get("width")?.as_f64()?, pos.get("height")?.as_f64()?) { return None; }
    let fill = extract_pbir_solid_color_literal(visual.pointer("/objects/fill/0/properties/fillColor")?)?;
    valid_rectangle_color(&fill).then_some(fill)
}

// The Acme basicShape contract: opaque right-arrow, 1px solid stroke,
// fixed source layer 12000. Other arrow styles/positions remain omissions.
fn plain_arrow_colors(vj: &JsonValue, visual: &JsonValue) -> Option<(String, String)> {
    let objects = visual.get("objects")?.as_object()?;
    if objects.len() != 3 || visual.get("query").is_some()
        || vj.get("filterConfig").is_some() || vj.get("parentGroupName").is_some() { return None; }
    for (key, count) in [("general",1),("fill",2),("line",2)] {
        let arr = objects.get(key)?.as_array()?;
        if arr.len() != 1 || arr[0].get("selector").is_some()
            || arr[0].get("properties")?.as_object()?.len() != count { return None; }
    }
    let literal = |path: &str| visual.pointer(path).and_then(JsonValue::as_str);
    if literal("/objects/general/0/properties/shapeType/expr/Literal/Value") != Some("'arrow'")
        || literal("/objects/fill/0/properties/show/expr/Literal/Value") != Some("true")
        || literal("/objects/line/0/properties/weight/expr/Literal/Value") != Some("1D") { return None; }
    let containers = visual.get("visualContainerObjects")?.as_object()?;
    if containers.len() != 3 { return None; }
    for key in ["title","background","border"] {
        let arr = containers.get(key)?.as_array()?;
        if arr.len() != 1 || arr[0].get("selector").is_some()
            || arr[0].pointer("/properties/show/expr/Literal/Value")?.as_str()? != "false" { return None; }
    }
    let pos = vj.get("position")?;
    if pos.get("z")?.as_f64()? != 12000.0 || pos.get("rotation").is_some()
        || !valid_rectangle_geometry(pos.get("x")?.as_f64()?, pos.get("y")?.as_f64()?,
            pos.get("width")?.as_f64()?, pos.get("height")?.as_f64()?) { return None; }
    let fill = extract_pbir_solid_color_literal(visual.pointer("/objects/fill/0/properties/fillColor")?)?;
    let line = extract_pbir_solid_color_literal(visual.pointer("/objects/line/0/properties/lineColor")?)?;
    (valid_rectangle_color(&fill) && valid_rectangle_color(&line)).then_some((fill,line))
}

fn parse_pbir_visual_json(vj: &JsonValue, page_id: &str, v_idx: usize) -> Option<PbiVisualMeta> {
    let visual_obj = vj.get("visual")?;
    let orig_type = visual_obj
        .get("visualType")
        .and_then(|v| v.as_str())
        .unwrap_or("clusteredColumnChart")
        .to_string();

    let orig_lower = orig_type.to_lowercase();
    let rectangle_fill = if orig_lower == "shape" {
        Some(background_rectangle_fill(vj, visual_obj)?)
    } else if orig_lower == "image" {
        return None;
    } else { None };
    let arrow_colors = if orig_lower == "basicshape" { Some(plain_arrow_colors(vj, visual_obj)?) } else { None };

    let mut mapped_type = if rectangle_fill.is_some() { "rectangle".to_string() }
        else if arrow_colors.is_some() { "arrow".to_string() }
        else { map_pbi_visual_type(&orig_type).to_string() };

    let pos = vj.get("position");
    let x = pos.and_then(|p| p.get("x")).and_then(|v| v.as_f64()).unwrap_or(20.0);
    let y = pos.and_then(|p| p.get("y")).and_then(|v| v.as_f64()).unwrap_or(20.0);
    let w = pos.and_then(|p| p.get("width")).and_then(|v| v.as_f64()).unwrap_or(320.0);
    let h = pos.and_then(|p| p.get("height")).and_then(|v| v.as_f64()).unwrap_or(240.0);

    let mut table_hint: Option<String> = None;
    let mut category_field: Option<String> = None;
    let mut legend_field: Option<String> = None;
    let mut value_fields = Vec::new();
    let mut drill_fields: Vec<String> = Vec::new();
    let mut legend_drill_fields: Vec<String> = Vec::new();

    if let Some(qstate) = visual_obj
        .get("query")
        .and_then(|q| q.get("queryState"))
        .and_then(|s| s.as_object())
    {
        for (role, role_obj) in qstate {
            let role_l = role.to_lowercase();
            let Some(projs) = role_obj.get("projections").and_then(|p| p.as_array()) else {
                continue;
            };
            for proj in projs {
                let qref = proj.get("queryRef").and_then(|v| v.as_str());
                let extracted = if qref.is_some_and(|q| q.contains(".Variation.Date Hierarchy.")) {
                    qref.map(normalize_pbir_query_ref)
                } else if let Some(field) = proj.get("field") {
                    extract_pbir_field_entity_prop(field)
                        .or_else(|| qref.map(normalize_pbir_query_ref))
                } else {
                    qref.map(normalize_pbir_query_ref)
                };

                let Some((tbl, fld)) = extracted else {
                    continue;
                };

                if let Some(ref t) = tbl {
                    let is_measure_host = t.eq_ignore_ascii_case("medidas") || t.eq_ignore_ascii_case("measures");
                    if table_hint.is_none() || (!is_measure_host && table_hint.as_deref().is_some_and(|cur| cur.eq_ignore_ascii_case("medidas"))) {
                        table_hint = Some(t.clone());
                    }
                }

                let is_slicer = mapped_type == "slicer";
                if role_l == "category"
                    || role_l == "rows"
                    || role_l == "x"
                    || (is_slicer && role_l == "values")
                {
                    let qualified = match &tbl {
                        Some(t) if !t.eq_ignore_ascii_case("medidas") => format!("{}.{}", t, fld),
                        _ => fld,
                    };
                    if category_field.is_none() {
                        category_field = Some(qualified);
                    } else if !is_slicer && !drill_fields.contains(&qualified) {
                        // v0.10 Frente G: projeções seguintes = hierarquia de drill / linhas da matriz.
                        drill_fields.push(qualified);
                    }
                } else if role_l == "series" || role_l == "columns" || role_l == "legend" {
                    let qualified = match &tbl {
                        Some(t) if !t.eq_ignore_ascii_case("medidas") => format!("{}.{}", t, fld),
                        _ => fld,
                    };
                    if legend_field.is_none() {
                        legend_field = Some(qualified);
                    } else if mapped_type == "matrix" && !legend_drill_fields.contains(&qualified) {
                        // v0.11 Rodada 2 (Frente I): projeções seguintes = níveis extras das colunas da matriz.
                        legend_drill_fields.push(qualified);
                    }
                } else if role_l == "y"
                    || role_l == "y2"
                    || role_l == "values"
                    || role_l == "size"
                    || role_l == "data"
                {
                    value_fields.push(fld);
                }
            }
        }
    }

    if mapped_type == "card" && value_fields.len() > 1 {
        mapped_type = "multi-card".to_string();
    }

    let column_count = extract_pbir_column_count(visual_obj);
    let slicer_mode = match orig_lower.as_str() {
        "advancedslicervisual" => Some("tiles".to_string()),
        "slicer" => Some("dropdown".to_string()),
        _ => None,
    };
    let (action_type, action_target) = if mapped_type == "action-button" {
        extract_pbir_action_link(visual_obj)
    } else {
        (None, None)
    };
    let text_content = if mapped_type == "textbox" {
        extract_pbir_textbox_text(visual_obj)
    } else {
        None
    };
    let filters = extract_pbir_filters(vj);
    let (sort_field, sort_order) =
        extract_pbir_sort_definition(visual_obj, category_field.as_deref(), &value_fields);
    let conditional_formats = extract_pbir_conditional_formats(visual_obj, category_field.as_deref(), &value_fields);
    let slicer_self_filter = if mapped_type == "slicer" {
        extract_pbir_slicer_self_filter(visual_obj)
    } else {
        PbirSlicerSelfFilter::default()
    };
    let slicer_show_search = if mapped_type == "slicer" {
        extract_pbir_slicer_show_search(visual_obj)
    } else {
        None
    };
    // v0.12 Rodada 4 (Frente H): subtotal/total liga-desliga por nível (round-trip
    // com `pbip_writer::write_pbip_project`, que grava nos mesmos objetos).
    // Reconstrói a mesma lista de campos usada por `matrixRowFields`/
    // `matrixColumnFields` (TS: `drillConfigFromPbiMeta`) para casar o
    // `selector.metadata` de cada entrada por nível com seu índice.
    let row_field_list: Vec<String> = category_field.iter().cloned().chain(drill_fields.iter().cloned()).collect();
    let col_field_list: Vec<String> = legend_field.iter().cloned().chain(legend_drill_fields.iter().cloned()).collect();
    let matrix_subtotals = extract_pbir_matrix_subtotals(visual_obj, &row_field_list, &col_field_list);
    let matrix_totals = extract_pbir_matrix_totals(visual_obj);

    let id = vj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}_v{}", page_id, v_idx + 1));
    let mut title = extract_pbir_visual_title(visual_obj)
        .or_else(|| value_fields.first().cloned())
        .or_else(|| category_field.clone())
        .unwrap_or_else(|| format!("Visual {}", v_idx + 1));

    if mapped_type == "action-button" {
        title = match action_type.as_deref() {
            Some("back") => "Voltar".to_string(),
            Some("page-navigation") => "Navegar".to_string(),
            _ => "Botão".to_string(),
        };
    } else if mapped_type == "textbox" {
        if let Some(ref txt) = text_content {
            let first_line = txt.lines().next().unwrap_or("Texto").trim();
            if !first_line.is_empty() {
                title = first_line.chars().take(48).collect();
            }
        }
    }

    Some(PbiVisualMeta {
        id,
        visual_type: mapped_type,
        original_visual_type: orig_type,
        title,
        x,
        y,
        w,
        h,
        table_hint,
        category_field,
        legend_field,
        value_fields,
        drill_fields,
        legend_drill_fields,
        column_count,
        slicer_mode,
        action_type,
        action_target,
        text_content,
        filters,
        sort_field,
        sort_order,
        conditional_formats,
        slicer_between_start: slicer_self_filter.between_start,
        slicer_between_end: slicer_self_filter.between_end,
        slicer_relative_anchor: slicer_self_filter.relative_anchor,
        slicer_relative_count: slicer_self_filter.relative_count,
        slicer_relative_unit: slicer_self_filter.relative_unit,
        slicer_relative_include_today: slicer_self_filter.relative_include_today,
        slicer_show_search,
        border_color: if rectangle_fill.is_some() { None } else if let Some((_,line)) = &arrow_colors { Some(line.clone()) } else { extract_pbir_container_color(visual_obj, vj, "border") },
        background_color: rectangle_fill.or_else(|| arrow_colors.map(|(fill,_)| fill)).or_else(|| extract_pbir_container_color(visual_obj, vj, "background")),
        matrix_row_subtotals_enabled: matrix_subtotals.row_subtotals_enabled,
        matrix_column_subtotals_enabled: matrix_subtotals.column_subtotals_enabled,
        matrix_row_subtotals_per_level: matrix_subtotals.row_per_level,
        matrix_column_subtotals_per_level: matrix_subtotals.column_per_level,
        matrix_row_subtotals_position: matrix_subtotals.row_position,
        matrix_subtotal_label: matrix_subtotals.label,
        matrix_row_totals: matrix_totals.0,
        matrix_column_totals: matrix_totals.1,
    })
}

/// Reads the first entry of PBIR `visual.query.sortDefinition.sort` into a
/// VetroBI (sortField, sortOrder) pair. Column fields that match the visual's
/// category keep its (possibly table-qualified) name; measures stay bare.
fn extract_pbir_sort_definition(
    visual_obj: &JsonValue,
    category_field: Option<&str>,
    value_fields: &[String],
) -> (Option<String>, Option<String>) {
    let Some(first) = visual_obj
        .get("query")
        .and_then(|q| q.get("sortDefinition"))
        .and_then(|sd| sd.get("sort"))
        .and_then(|s| s.as_array())
        .and_then(|a| a.first())
    else {
        return (None, None);
    };
    let order = first
        .get("direction")
        .and_then(|d| d.as_str())
        .map(|d| if d.eq_ignore_ascii_case("descending") { "desc" } else { "asc" }.to_string());
    let is_measure = first.get("field").and_then(|f| f.get("Measure")).is_some();
    let field = first.get("field").and_then(extract_pbir_field_entity_prop).map(|(tbl, prop)| {
        let bare_cat = category_field.map(|c| c.rsplit('.').next().unwrap_or(c));
        if is_measure || value_fields.iter().any(|v| v.eq_ignore_ascii_case(&prop)) {
            prop
        } else if bare_cat.is_some_and(|c| c.eq_ignore_ascii_case(&prop)) {
            category_field.unwrap_or(&prop).to_string()
        } else {
            match tbl {
                Some(t) if !t.eq_ignore_ascii_case("medidas") => format!("{}.{}", t, prop),
                _ => prop,
            }
        }
    });
    (field, order)
}

fn strip_pbir_literal(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        return trimmed[1..trimmed.len() - 1].replace("''", "'");
    }
    if let Some(stripped) = trimmed.strip_suffix('L').or_else(|| trimmed.strip_suffix('D')) {
        if stripped.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '.') {
            return stripped.to_string();
        }
    }
    trimmed.to_string()
}

fn extract_pbir_visual_title(visual_obj: &JsonValue) -> Option<String> {
    let titles = visual_obj
        .get("visualContainerObjects")
        .and_then(|o| o.get("title"))
        .and_then(|v| v.as_array())?;
    for item in titles {
        if let Some(raw) = item
            .get("properties")
            .and_then(|p| p.get("text"))
            .and_then(|t| t.get("expr"))
            .and_then(|e| e.get("Literal"))
            .and_then(|l| l.get("Value"))
            .and_then(|v| v.as_str())
        {
            let clean = strip_pbir_literal(raw);
            if !clean.is_empty() {
                return Some(clean);
            }
        }
    }
    None
}

/// Formatação condicional (v0.10 Frente B): lê `objects.values` (card de
/// formatação por coluna de tabela/matriz) e `objects.dataPoint` (gráficos),
/// mapeando `backColor`/`fontColor` com `FillRule` (`linearGradient2`/`3`)
/// ou `Conditional` (regras, primeira que casa vence) e `dataBars`. Formatos
/// não reconhecidos (ex.: medida-como-cor, ícones por `Conditional` em
/// `icon.value`) são ignorados com segurança — ver relatório da Frente B.
fn extract_pbir_conditional_formats(
    visual_obj: &JsonValue,
    category_field: Option<&str>,
    value_fields: &[String],
) -> Vec<PbiConditionalFormatMeta> {
    let mut out = Vec::new();
    let objects = match visual_obj.get("objects").and_then(|o| o.as_object()) {
        Some(o) => o,
        None => return out,
    };

    let default_field = value_fields
        .first()
        .cloned()
        .or_else(|| category_field.map(str::to_string));

    for card_name in ["values", "dataPoint"] {
        let Some(entries) = objects.get(card_name).and_then(|v| v.as_array()) else {
            continue;
        };
        for entry in entries {
            let apply_to = entry
                .get("selector")
                .and_then(|s| s.get("metadata"))
                .and_then(|m| m.as_str())
                .map(|m| normalize_pbir_query_ref(m).1)
                .or_else(|| default_field.clone());
            let Some(apply_to) = apply_to else { continue };
            let Some(props) = entry.get("properties").and_then(|p| p.as_object()) else {
                continue;
            };

            if let Some(color_prop) = props.get("backColor") {
                if let Some(cf) = parse_pbir_color_property(color_prop, "background", &apply_to) {
                    out.push(cf);
                }
            }
            if let Some(color_prop) = props.get("fontColor") {
                if let Some(cf) = parse_pbir_color_property(color_prop, "fontColor", &apply_to) {
                    out.push(cf);
                }
            }
            if let Some(data_bars) = props.get("dataBars") {
                if let Some(cf) = parse_pbir_data_bars(data_bars, &apply_to) {
                    out.push(cf);
                }
            }
            if let Some(icon_prop) = props.get("icon") {
                if let Some(cf) = parse_pbir_icon_conditional(icon_prop, &apply_to) {
                    out.push(cf);
                }
            }
        }
    }

    out
}

/// Lê o literal de cor de um nó PBIR (`solid.color.expr.Literal.Value`),
/// devolvendo o hex sem aspas (ex.: `"'#FF0000'"` -> `"#FF0000"`).
fn extract_pbir_solid_color_literal(node: &JsonValue) -> Option<String> {
    let raw = node
        .get("solid")
        .and_then(|s| s.get("color"))
        .and_then(|c| c.get("expr"))
        .and_then(|e| e.get("Literal"))
        .and_then(|l| l.get("Value"))
        .and_then(|v| v.as_str())?;
    let clean = strip_pbir_literal(raw);
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn extract_pbir_number_literal(node: &JsonValue) -> Option<f64> {
    let raw = node.get("Literal").and_then(|l| l.get("Value")).and_then(|v| v.as_str())?;
    strip_pbir_literal(raw).parse::<f64>().ok()
}

/// `backColor`/`fontColor` pode ser cor fixa (não é condicional — ignorado),
/// `FillRule` (gradiente) ou `Conditional` (regras).
fn parse_pbir_color_property(node: &JsonValue, target: &str, apply_to: &str) -> Option<PbiConditionalFormatMeta> {
    let expr = node.get("solid").and_then(|s| s.get("color")).and_then(|c| c.get("expr"))?;

    if let Some(fill_rule) = expr.get("FillRule") {
        return parse_pbir_fill_rule(fill_rule, target, apply_to);
    }
    if let Some(conditional) = expr.get("Conditional") {
        return parse_pbir_conditional_cases(conditional, target, apply_to);
    }
    // Literal simples (cor fixa, sem variação por valor): não é formatação
    // condicional, então é ignorado aqui com segurança.
    None
}

fn parse_pbir_stop(node: &JsonValue) -> Option<PbiCondFormatStopMeta> {
    let color = node
        .get("color")
        .and_then(|c| c.get("expr"))
        .and_then(|e| e.get("Literal"))
        .and_then(|l| l.get("Value"))
        .and_then(|v| v.as_str())
        .map(strip_pbir_literal)?;
    let value = node.get("value").and_then(extract_pbir_number_literal);
    let kind = if value.is_some() { "number".to_string() } else { "lowest".to_string() };
    Some(PbiCondFormatStopMeta { kind, value, color })
}

fn parse_pbir_fill_rule(fill_rule: &JsonValue, target: &str, apply_to: &str) -> Option<PbiConditionalFormatMeta> {
    if let Some(g2) = fill_rule.get("linearGradient2") {
        let mut min = parse_pbir_stop(g2.get("min")?)?;
        let mut max = parse_pbir_stop(g2.get("max")?)?;
        if min.value.is_none() {
            min.kind = "lowest".to_string();
        }
        if max.value.is_none() {
            max.kind = "highest".to_string();
        }
        return Some(PbiConditionalFormatMeta {
            target: target.to_string(),
            apply_to: apply_to.to_string(),
            mode: "gradient".to_string(),
            rules: Vec::new(),
            gradient_min: Some(min),
            gradient_mid: None,
            gradient_max: Some(max),
            data_bar_positive: None,
            data_bar_negative: None,
            icon_set: None,
        });
    }
    if let Some(g3) = fill_rule.get("linearGradient3") {
        let mut min = parse_pbir_stop(g3.get("min")?)?;
        let mid = parse_pbir_stop(g3.get("mid")?)?;
        let mut max = parse_pbir_stop(g3.get("max")?)?;
        if min.value.is_none() {
            min.kind = "lowest".to_string();
        }
        if max.value.is_none() {
            max.kind = "highest".to_string();
        }
        return Some(PbiConditionalFormatMeta {
            target: target.to_string(),
            apply_to: apply_to.to_string(),
            mode: "gradient".to_string(),
            rules: Vec::new(),
            gradient_min: Some(min),
            gradient_mid: Some(mid),
            gradient_max: Some(max),
            data_bar_positive: None,
            data_bar_negative: None,
            icon_set: None,
        });
    }
    // Outras formas de FillRule (ex.: linearGradient com apenas uma parada,
    // ou formas específicas de outra versão do schema) não são reconhecidas.
    None
}

/// `ComparisonKind`: 0=Equal, 1=GreaterThan, 2=GreaterThanOrEqual,
/// 3=LessThan, 4=LessThanOrEqual — conferido contra o schema oficial
/// (`QueryComparisonKind` em
/// developer.microsoft.com/json-schemas/fabric/item/report/definition/semanticQuery/1.4.0/schema.json).
/// A Rodada 1 tinha 3 e 4 trocados (3=LessThanOrEqual, 4=LessThan); corrigido
/// na Frente H — ver `test_comparison_kind_matches_pbir_schema`. Cases são
/// avaliados na ordem; a primeira que casa vence, como no motor
/// (`src/engine/conditionalFormat.ts`).
fn comparison_kind_to_operator(kind: i64) -> Option<&'static str> {
    match kind {
        0 => Some("=="),
        1 => Some(">"),
        2 => Some(">="),
        3 => Some("<"),
        4 => Some("<="),
        _ => None,
    }
}

/// Inverso de `comparison_kind_to_operator`, usado pelo exportador para
/// regravar `Conditional.Cases` no PBIR a partir de `ConditionalFormatRule`.
pub fn operator_to_comparison_kind(op: &str) -> Option<i64> {
    match op {
        "==" => Some(0),
        ">" => Some(1),
        ">=" => Some(2),
        "<" => Some(3),
        "<=" => Some(4),
        _ => None, // "between" não tem ComparisonKind único no PBIR (ver pbip_writer).
    }
}

fn parse_pbir_conditional_cases(conditional: &JsonValue, target: &str, apply_to: &str) -> Option<PbiConditionalFormatMeta> {
    let cases = conditional.get("Cases").and_then(|c| c.as_array())?;
    let mut rules = Vec::new();
    for case in cases {
        let comparison = case.get("Condition").and_then(|c| c.get("Comparison"))?;
        let kind = comparison.get("ComparisonKind").and_then(|k| k.as_i64())?;
        let operator = comparison_kind_to_operator(kind)?;
        let threshold = comparison
            .get("Right")
            .and_then(extract_pbir_number_literal)?;
        let color = case
            .get("Value")
            .and_then(|v| v.get("Literal"))
            .and_then(|l| l.get("Value"))
            .and_then(|v| v.as_str())
            .map(strip_pbir_literal)?;
        rules.push(PbiCondFormatRuleMeta {
            operator: operator.to_string(),
            value: threshold,
            value2: None,
            color,
        });
    }
    if rules.is_empty() {
        return None;
    }
    Some(PbiConditionalFormatMeta {
        target: target.to_string(),
        apply_to: apply_to.to_string(),
        mode: "rules".to_string(),
        rules,
        gradient_min: None,
        gradient_mid: None,
        gradient_max: None,
        data_bar_positive: None,
        data_bar_negative: None,
        icon_set: None,
    })
}

fn parse_pbir_data_bars(node: &JsonValue, apply_to: &str) -> Option<PbiConditionalFormatMeta> {
    let positive = node.get("positiveColor").and_then(extract_pbir_solid_color_literal);
    let negative = node.get("negativeColor").and_then(extract_pbir_solid_color_literal);
    if positive.is_none() && negative.is_none() {
        return None;
    }
    Some(PbiConditionalFormatMeta {
        target: "dataBar".to_string(),
        apply_to: apply_to.to_string(),
        mode: "rules".to_string(),
        rules: Vec::new(),
        gradient_min: None,
        gradient_mid: None,
        gradient_max: None,
        data_bar_positive: positive,
        data_bar_negative: negative,
        icon_set: None,
    })
}

/// Infere o conjunto de ícones (`'arrows' | 'traffic' | 'flags'`) a partir
/// do nome literal do ícone PBIR (ex.: `'ArrowsIcon0'`, `'TrafficIcon2'`,
/// `'FlagsIcon1'`). O VetroBI escreve esses nomes no exportador
/// (`pbip_writer::icon_literal_for_rule`); nomes reais do Power BI Desktop
/// (ex.: `'SymbolMedium'`) não identificam o conjunto de forma confiável —
/// nesse caso cai no padrão `'arrows'`.
fn icon_set_from_literal(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.contains("traffic") || lower.contains("circle") {
        "traffic"
    } else if lower.contains("flag") {
        "flags"
    } else {
        "arrows"
    }
}

/// Ícones por `Conditional` (v0.10 Frente H): `properties.icon.value.expr.Conditional`,
/// com `Cases` no mesmo formato de `parse_pbir_conditional_cases`, mas o
/// `Value.Literal.Value` de cada caso é o nome do ícone (string), não uma
/// cor. O conjunto de ícones é inferido do primeiro nome reconhecido (ver
/// `icon_set_from_literal`); a cor de cada regra fica vazia (o motor usa a
/// cor padrão do conjunto por posição — `ICON_SETS` em
/// `src/engine/conditionalFormat.ts`).
fn parse_pbir_icon_conditional(icon_node: &JsonValue, apply_to: &str) -> Option<PbiConditionalFormatMeta> {
    let conditional = icon_node.get("value").and_then(|v| v.get("expr")).and_then(|e| e.get("Conditional"))?;
    let cases = conditional.get("Cases").and_then(|c| c.as_array())?;
    let mut rules = Vec::new();
    let mut icon_set: Option<&'static str> = None;
    for case in cases {
        let comparison = case.get("Condition").and_then(|c| c.get("Comparison"))?;
        let kind = comparison.get("ComparisonKind").and_then(|k| k.as_i64())?;
        let operator = comparison_kind_to_operator(kind)?;
        let threshold = comparison.get("Right").and_then(extract_pbir_number_literal)?;
        let icon_name = case
            .get("Value")
            .and_then(|v| v.get("Literal"))
            .and_then(|l| l.get("Value"))
            .and_then(|v| v.as_str())
            .map(strip_pbir_literal)
            .unwrap_or_default();
        if icon_set.is_none() && !icon_name.is_empty() {
            icon_set = Some(icon_set_from_literal(&icon_name));
        }
        rules.push(PbiCondFormatRuleMeta {
            operator: operator.to_string(),
            value: threshold,
            value2: None,
            color: String::new(),
        });
    }
    if rules.is_empty() {
        return None;
    }
    Some(PbiConditionalFormatMeta {
        target: "icon".to_string(),
        apply_to: apply_to.to_string(),
        mode: "rules".to_string(),
        rules,
        gradient_min: None,
        gradient_mid: None,
        gradient_max: None,
        data_bar_positive: None,
        data_bar_negative: None,
        icon_set: Some(icon_set.unwrap_or("arrows").to_string()),
    })
}

/// Self-filter do segmentador (`objects.general.properties.filter`), onde o
/// Power BI guarda a seleção padrão/intervalo do segmentador (ver
/// "Slicer Default Selected Values" na documentação PBIR). A Frente H lê
/// `Between` (modo `'between'`) e `DateSpan`/`DateAdd` (modo `'relative-date'`)
/// aqui para fechar o round-trip; a caixa de busca (`showSearch`) é lida à
/// parte em `extract_pbir_slicer_show_search`.
#[derive(Default)]
struct PbirSlicerSelfFilter {
    between_start: Option<String>,
    between_end: Option<String>,
    relative_anchor: Option<String>,
    relative_count: Option<f64>,
    relative_unit: Option<String>,
    relative_include_today: Option<bool>,
}

fn strip_literal_any(node: &JsonValue) -> Option<String> {
    let raw = node.get("Literal").and_then(|l| l.get("Value")).and_then(|v| v.as_str())?;
    Some(strip_pbir_literal(raw))
}

fn extract_pbir_slicer_self_filter(visual_obj: &JsonValue) -> PbirSlicerSelfFilter {
    let condition = visual_obj
        .get("objects")
        .and_then(|o| o.get("general"))
        .and_then(|g| g.as_array())
        .and_then(|arr| arr.first())
        .and_then(|e| e.get("properties"))
        .and_then(|p| p.get("filter"))
        .and_then(|f| f.get("filter"))
        .and_then(|f| f.get("Where"))
        .and_then(|w| w.as_array())
        .and_then(|arr| arr.first())
        .and_then(|w0| w0.get("Condition"));
    let Some(condition) = condition else {
        return PbirSlicerSelfFilter::default();
    };
    if let Some(between) = condition.get("Between") {
        let start = between.get("LowerBound").and_then(strip_literal_any);
        let end = between.get("UpperBound").and_then(strip_literal_any);
        return PbirSlicerSelfFilter { between_start: start, between_end: end, ..Default::default() };
    }
    if let Some(date_span) = condition.get("DateSpan") {
        let anchor = date_span.get("anchor").and_then(|v| v.as_str()).map(str::to_string);
        let count = date_span.get("count").and_then(|v| v.as_f64());
        let unit = date_span.get("unit").and_then(|v| v.as_str()).map(str::to_string);
        let include_today = date_span.get("includeToday").and_then(|v| v.as_bool());
        return PbirSlicerSelfFilter {
            relative_anchor: anchor,
            relative_count: count,
            relative_unit: unit,
            relative_include_today: include_today,
            ..Default::default()
        };
    }
    PbirSlicerSelfFilter::default()
}

/// v0.12 Rodada 4 (Frente H): `objects.subTotals` do `pivotTable` — lido de
/// `visual.json` igual é gravado por `pbip_writer::build_pbir_matrix_subtotal_objects`.
/// Esquema confirmado contra a documentação oficial do "Total and Subtotal
/// API" (`learn.microsoft.com/power-bi/developer/visuals/total-subtotal-api`:
/// `rowSubtotals`/`rowSubtotalsPerLevel`/`columnSubtotals`/`columnSubtotalsPerLevel`/
/// `levelSubtotalEnabled`/`rowSubtotalsType` no objeto `subTotals`) e contra
/// exemplos reais de tema/relatório PBIR (`rowSubtotalsPosition`,
/// `rowSubtotalsLabel`) levantados para esta frente — ver relatório.
/// Entrada 0 = propriedades gerais; entradas seguintes (com `selector.metadata`
/// = campo qualificado) = `levelSubtotalEnabled: false` por nível desligado.
#[derive(Default)]
struct PbirMatrixSubtotals {
    row_subtotals_enabled: Option<bool>,
    column_subtotals_enabled: Option<bool>,
    row_per_level: Vec<bool>,
    column_per_level: Vec<bool>,
    row_position: Option<String>,
    label: Option<String>,
}

fn extract_pbir_bool_literal(node: &JsonValue) -> Option<bool> {
    let raw = node.get("expr").and_then(|e| e.get("Literal")).and_then(|l| l.get("Value")).and_then(|v| v.as_str())?;
    Some(strip_pbir_literal(raw).eq_ignore_ascii_case("true"))
}

fn extract_pbir_string_literal(node: &JsonValue) -> Option<String> {
    let raw = node.get("expr").and_then(|e| e.get("Literal")).and_then(|l| l.get("Value")).and_then(|v| v.as_str())?;
    let clean = strip_pbir_literal(raw);
    if clean.is_empty() { None } else { Some(clean) }
}

fn extract_pbir_matrix_subtotals(visual_obj: &JsonValue, row_fields: &[String], col_fields: &[String]) -> PbirMatrixSubtotals {
    let mut out = PbirMatrixSubtotals::default();
    let Some(entries) = visual_obj.get("objects").and_then(|o| o.get("subTotals")).and_then(|v| v.as_array()) else {
        return out;
    };
    out.row_per_level = vec![true; row_fields.len()];
    out.column_per_level = vec![true; col_fields.len()];
    for entry in entries {
        let Some(props) = entry.get("properties").and_then(|p| p.as_object()) else { continue };
        let selector = entry.get("selector").and_then(|s| s.get("metadata")).and_then(|v| v.as_str());
        if let Some(field) = selector {
            // Entrada por nível: `levelSubtotalEnabled: false` desliga aquele campo
            // (linha OU coluna — procura nos dois, o campo só existe num dos lados).
            let enabled = props.get("levelSubtotalEnabled").and_then(extract_pbir_bool_literal).unwrap_or(true);
            let (tbl, bare) = normalize_pbir_query_ref(field);
            let matches = |f: &str| f.eq_ignore_ascii_case(field) || f.eq_ignore_ascii_case(&bare) || tbl.as_deref().is_some_and(|t| f.eq_ignore_ascii_case(&format!("{}.{}", t, bare)));
            if let Some(i) = row_fields.iter().position(|f| matches(f)) {
                out.row_per_level[i] = enabled;
            } else if let Some(i) = col_fields.iter().position(|f| matches(f)) {
                out.column_per_level[i] = enabled;
            }
            continue;
        }
        if let Some(v) = props.get("rowSubtotals").and_then(extract_pbir_bool_literal) {
            out.row_subtotals_enabled = Some(v);
        }
        if let Some(v) = props.get("columnSubtotals").and_then(extract_pbir_bool_literal) {
            out.column_subtotals_enabled = Some(v);
        }
        if let Some(v) = props.get("rowSubtotalsPosition").and_then(extract_pbir_string_literal) {
            out.row_position = Some(v);
        }
        if let Some(v) = props.get("rowSubtotalsLabel").and_then(extract_pbir_string_literal) {
            out.label = Some(v);
        }
    }
    out
}

/// `objects.total` (card "Totais" do Power BI Desktop): `rowTotals`/`columnTotals`
/// — nomes de propriedade conforme pedidos no contrato desta frente
/// (`docs/V012.md` Rodada 4); não confirmados 1:1 contra o schema oficial (que
/// documenta só um `totals` booleano único em exemplos de tema), então o
/// round-trip é fechado pelo PRÓPRIO escritor desta frente — ver relatório.
fn extract_pbir_matrix_totals(visual_obj: &JsonValue) -> (Option<bool>, Option<bool>) {
    let Some(entry) = visual_obj
        .get("objects")
        .and_then(|o| o.get("total"))
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
    else {
        return (None, None);
    };
    let Some(props) = entry.get("properties").and_then(|p| p.as_object()) else {
        return (None, None);
    };
    (
        props.get("rowTotals").and_then(extract_pbir_bool_literal),
        props.get("columnTotals").and_then(extract_pbir_bool_literal),
    )
}

/// Caixa de busca do segmentador: `objects.searchBox[0].properties.show`.
/// Nome de objeto/propriedade por convenção (o card de formatação do
/// segmentador nativo inclui `searchBox` segundo a referência PBIR
/// consultada), não confirmado contra o schema oficial — documentado no
/// relatório da Frente H. O round-trip funciona porque o exportador grava
/// no mesmo lugar.
fn extract_pbir_slicer_show_search(visual_obj: &JsonValue) -> Option<bool> {
    let raw = visual_obj
        .get("objects")
        .and_then(|o| o.get("searchBox"))
        .and_then(|arr| arr.as_array())
        .and_then(|arr| arr.first())
        .and_then(|e| e.get("properties"))
        .and_then(|p| p.get("show"))
        .and_then(|s| s.get("expr"))
        .and_then(|e| e.get("Literal"))
        .and_then(|l| l.get("Value"))
        .and_then(|v| v.as_str())?;
    Some(strip_pbir_literal(raw).eq_ignore_ascii_case("true"))
}

/// Cor de fundo/borda do visual: `visual.visualContainerObjects.<card>[0].properties.color`
/// (card = `"background"` ou `"border"`), espelhando o que o exportador
/// grava em `save_pbip_project` (Frente H).
fn extract_pbir_container_color(visual_obj: &JsonValue, _vj: &JsonValue, card: &str) -> Option<String> {
    visual_obj
        .get("visualContainerObjects")
        .and_then(|o| o.get(card))
        .and_then(|arr| arr.as_array())
        .and_then(|arr| arr.first())
        .and_then(|e| e.get("properties"))
        .and_then(|p| p.get("color"))
        .and_then(extract_pbir_solid_color_literal)
}

fn extract_pbir_column_count(visual_obj: &JsonValue) -> Option<u32> {
    let layouts = visual_obj
        .get("objects")
        .and_then(|o| o.get("layout"))
        .and_then(|v| v.as_array())?;
    for lay in layouts {
        if let Some(raw) = lay
            .get("properties")
            .and_then(|p| p.get("columnCount"))
            .and_then(|c| c.get("expr"))
            .and_then(|e| e.get("Literal"))
            .and_then(|l| l.get("Value"))
            .and_then(|v| v.as_str())
        {
            if let Ok(parsed) = strip_pbir_literal(raw).parse::<u32>() {
                if parsed > 0 {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

fn extract_pbir_action_link(visual_obj: &JsonValue) -> (Option<String>, Option<String>) {
    let Some(links) = visual_obj
        .get("visualContainerObjects")
        .and_then(|o| o.get("visualLink"))
        .and_then(|v| v.as_array())
    else {
        return (None, None);
    };

    let mut action_type = None;
    let mut action_target = None;

    for link in links {
        let Some(props) = link.get("properties") else {
            continue;
        };
        if let Some(raw_type) = props
            .get("type")
            .and_then(|t| t.get("expr"))
            .and_then(|e| e.get("Literal"))
            .and_then(|l| l.get("Value"))
            .and_then(|v| v.as_str())
        {
            let clean = strip_pbir_literal(raw_type).to_lowercase();
            action_type = Some(match clean.as_str() {
                "back" => "back".to_string(),
                "pagenavigation" | "page-navigation" => "page-navigation".to_string(),
                other => other.to_string(),
            });
        }
        if let Some(raw_target) = props
            .get("navigationSection")
            .and_then(|t| t.get("expr"))
            .and_then(|e| e.get("Literal"))
            .and_then(|l| l.get("Value"))
            .and_then(|v| v.as_str())
        {
            let clean = strip_pbir_literal(raw_target);
            if !clean.is_empty() {
                action_target = Some(clean);
            }
        }
    }

    (action_type, action_target)
}

fn extract_pbir_textbox_text(visual_obj: &JsonValue) -> Option<String> {
    let general = visual_obj
        .get("objects")
        .and_then(|o| o.get("general"))
        .and_then(|v| v.as_array())?;
    let mut lines = Vec::new();
    for item in general {
        let Some(paragraphs) = item
            .get("properties")
            .and_then(|p| p.get("paragraphs"))
            .and_then(|p| p.as_array())
        else {
            continue;
        };
        for para in paragraphs {
            let mut para_text = String::new();
            if let Some(runs) = para.get("textRuns").and_then(|r| r.as_array()) {
                for run in runs {
                    if let Some(val) = run.get("value").and_then(|v| v.as_str()) {
                        para_text.push_str(val);
                    }
                }
            }
            if !para_text.is_empty() {
                lines.push(para_text);
            }
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

/// Single-column categorical text predicates. Other expressions are reported,
/// never silently converted from exclusion to inclusion.
fn extract_pbir_report_filters(container: &JsonValue, warnings: &mut Vec<String>) -> Vec<PbiReportFilterMeta> {
    let Some(items) = container.pointer("/filterConfig/filters") else { return vec![]; };
    let Some(items) = items.as_array() else {
        warnings.push("PBIR: invalid report filter metadata; report filters not imported.".into());
        return vec![];
    };
    let mut result = Vec::new();
    for (index,f) in items.iter().enumerate() {
        if f.get("filter").is_none() { continue; }
        let parse = || -> Option<PbiReportFilterMeta> {
            if f.get("type")?.as_str()? != "Categorical" { return None; }
            let (Some(table),column) = extract_pbir_field_entity_prop(f.get("field")?)? else { return None; };
            if f.pointer("/field/Column").is_none() { return None; }
            let clauses = f.pointer("/filter/Where")?.as_array()?;
            if clauses.len()!=1 { return None; }
            let cond = clauses[0].get("Condition")?;
            let (op, pred) = if let Some(p) = cond.get("In") { ("in",p) }
                else { ("notIn",cond.pointer("/Not/Expression/In")?) };
            let es=pred.get("Expressions")?.as_array()?;
            if es.len()!=1 { return None; }
            let node=es[0].get("Column")?;
            if node.get("Property")?.as_str()? != column { return None; }
            let source=node.pointer("/Expression/SourceRef")?;
            let entity=source.get("Entity").and_then(JsonValue::as_str).or_else(|| {
                let alias=source.get("Source")?.as_str()?;
                f.pointer("/filter/From")?.as_array()?.iter()
                    .find(|x|x.get("Name").and_then(JsonValue::as_str)==Some(alias))?
                    .get("Entity")?.as_str()
            })?;
            if entity!=table { return None; }
            let vals=pred.get("Values")?.as_array()?;
            if vals.is_empty() { return None; }
            let mut values=Vec::new();
            for row in vals {
                let tuple=row.as_array()?;
                if tuple.len()!=1 { return None; }
                let raw=tuple[0].pointer("/Literal/Value")?.as_str()?;
                if !raw.starts_with('\'') || !raw.ends_with('\'') || raw.len()<2 { return None; }
                values.push(strip_pbir_literal(raw));
            }
            Some(PbiReportFilterMeta{table,column,operator:op.into(),values})
        };
        if let Some(parsed)=parse(){result.push(parsed);}
        else { warnings.push(format!("PBIR: report filter {} unsupported; not imported.",index+1)); }
    }
    result
}

fn extract_pbir_filters(container: &JsonValue) -> Vec<PbiFilterMeta> {
    let mut out = Vec::new();
    let Some(filters) = container
        .get("filterConfig")
        .and_then(|fc| fc.get("filters"))
        .and_then(|f| f.as_array())
    else {
        return out;
    };

    for f in filters {
        let Some((Some(table), column)) = f.get("field").and_then(extract_pbir_field_entity_prop)
        else {
            continue;
        };
        let Some(where_arr) = f
            .get("filter")
            .and_then(|flt| flt.get("Where"))
            .and_then(|w| w.as_array())
        else {
            continue;
        };
        let mut values = Vec::new();
        for clause in where_arr {
            let Some(cond) = clause.get("Condition") else {
                continue;
            };
            if let Some(in_vals) = cond
                .get("In")
                .and_then(|i| i.get("Values"))
                .and_then(|v| v.as_array())
            {
                for row in in_vals {
                    let Some(tuple) = row.as_array() else {
                        continue;
                    };
                    if let Some(lit) = tuple
                        .first()
                        .and_then(|cell| cell.get("Literal"))
                        .and_then(|l| l.get("Value"))
                        .and_then(|v| v.as_str())
                    {
                        values.push(strip_pbir_literal(lit));
                    }
                }
            } else if let Some(cmp) = cond.get("Comparison") {
                if cmp.get("ComparisonKind").and_then(|k| k.as_i64()) == Some(0) {
                    if let Some(lit) = cmp
                        .get("Right")
                        .and_then(|r| r.get("Literal"))
                        .and_then(|l| l.get("Value"))
                        .and_then(|v| v.as_str())
                    {
                        values.push(strip_pbir_literal(lit));
                    }
                }
            }
        }
        if !values.is_empty() {
            out.push(PbiFilterMeta {
                table,
                column,
                values,
            });
        }
    }

    out
}

fn normalize_pbir_query_ref(qref: &str) -> (Option<String>, String) {
    // Handle Date Hierarchy refs like "dCalendario.Data.Variation.Date Hierarchy.Year"
    if qref.contains(".Variation.Date Hierarchy.") {
        let mut parts = qref.split('.');
        let tbl = parts.next().map(|s| s.trim().to_string());
        let level = qref.rsplit('.').next().unwrap_or("Data").trim();
        let mapped_col = match level.to_lowercase().as_str() {
            "year" => "Ano",
            "month" => "Mês",
            "day" => "Dia",
            "quarter" => "Trimestre",
            _ => "Data",
        };
        return (tbl, mapped_col.to_string());
    }
    split_query_ref(qref)
}

fn extract_pbir_field_entity_prop(field: &JsonValue) -> Option<(Option<String>, String)> {
    let node = field
        .get("Column")
        .or_else(|| field.get("Measure"))?;
    let entity = node
        .get("Expression")
        .and_then(|e| e.get("SourceRef"))
        .and_then(|s| s.get("Entity"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let prop = node.get("Property").and_then(|v| v.as_str())?.to_string();
    Some((entity, prop))
}

#[cfg(test)]
#[path = "tests_drill_import.rs"]
mod drill_import_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn navigation_respects_manifest_order_active_and_hidden_pages() {
        let dir = tempdir().unwrap();
        for (id, hidden, tooltip) in [("a", true, false), ("b", false, true), ("z", false, false)] {
            let folder = dir.path().join(id);
            fs::create_dir(&folder).unwrap();
            let mut meta = serde_json::json!({"name":id,"displayName":id});
            if hidden { meta["visibility"] = serde_json::json!("HiddenInViewMode"); }
            if tooltip { meta["type"] = serde_json::json!("Tooltip"); }
            fs::write(folder.join("page.json"), meta.to_string()).unwrap();
        }
        fs::write(dir.path().join("pages.json"), r#"{"pageOrder":["z","a","b"],"activePageName":"a"}"#).unwrap();
        let mut warnings = vec![];
        let (pages, active) = parse_pbir_pages(dir.path(), &mut warnings).unwrap();
        assert_eq!(pages.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["z","a","b"]);
        assert_eq!(active.as_deref(), Some("a"));
        assert!(pages[1].is_hidden && pages[2].is_tooltip);
        assert!(warnings.is_empty());

        fs::write(dir.path().join("pages.json"), r#"{"pageOrder":["b","b","missing","../outside",42],"activePageName":"missing"}"#).unwrap();
        let (pages, active) = parse_pbir_pages(dir.path(), &mut warnings).unwrap();
        assert_eq!(pages.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["b","a","z"]);
        assert_eq!(active.as_deref(), Some("z"));
        assert_eq!(warnings.len(), 3);
        fs::write(dir.path().join("pages.json"), "{broken").unwrap();
        let mut warnings = vec![];
        let (pages, active) = parse_pbir_pages(dir.path(), &mut warnings).unwrap();
        assert_eq!(pages.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a","b","z"]);
        assert_eq!(active.as_deref(), Some("z"));
        assert_eq!(warnings.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn navigation_refuses_outside_metadata_symlinks() {
        use std::os::unix::fs::symlink;
        let dir = tempdir().unwrap();
        let outside = tempdir().unwrap();
        fs::write(outside.path().join("pages.json"), r#"{"pageOrder":[]}"#).unwrap();
        symlink(outside.path().join("pages.json"), dir.path().join("pages.json")).unwrap();
        assert!(parse_pbir_pages(dir.path(), &mut vec![]).unwrap_err().contains("outside authorized"));
        fs::remove_file(dir.path().join("pages.json")).unwrap();
        fs::create_dir(outside.path().join("page")).unwrap();
        fs::write(outside.path().join("page/page.json"), r#"{"name":"outside"}"#).unwrap();
        symlink(outside.path().join("page"), dir.path().join("page")).unwrap();
        assert!(parse_pbir_pages(dir.path(), &mut vec![]).unwrap_err().contains("outside authorized"));
    }

    #[test]
    fn navigation_refuses_duplicate_page_identity() {
        let dir = tempdir().unwrap();
        for folder in ["one","two"] {
            fs::create_dir(dir.path().join(folder)).unwrap();
            fs::write(dir.path().join(folder).join("page.json"), r#"{"name":"duplicate"}"#).unwrap();
        }
        assert!(parse_pbir_pages(dir.path(), &mut vec![]).unwrap_err().contains("duplicate"));
    }

    #[test]
    fn pbir_reports_omitted_visuals_without_creating_placeholders() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("page1");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("page.json"), r#"{"name":"page1","displayName":"Overview"}"#).unwrap();
        for (id, raw) in [
            ("s", r#"{"name":"s","visual":{"visualType":"shape"}}"#),
            ("b", r#"{"name":"b","visual":{"visualType":"basicShape"}}"#),
            ("i", r#"{"name":"i","visual":{"visualType":"image"}}"#),
            ("g", r#"{"name":"g"}"#),
            ("c", r#"{"name":"c","visual":{"visualType":"card"}}"#),
        ] {
            let v = p.join("visuals").join(id);
            fs::create_dir_all(&v).unwrap();
            fs::write(v.join("visual.json"), raw).unwrap();
        }
        let mut warnings = Vec::new();
        let (pages, _) = parse_pbir_pages(dir.path(), &mut warnings).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].visuals.len(), 1);
        assert_eq!(pages[0].visuals[0].id, "c");
        assert_eq!(warnings, vec![
            "PBIR: page page1: 1 omitted visual record(s) (image); not imported.".to_string(),
            "PBIR: page page1: 1 omitted visual record(s) (other); not imported.".to_string(),
            "PBIR: page page1: 2 omitted visual record(s) (shape); not imported.".to_string(),
        ]);
    }

    #[test]
    fn report_filters_preserve_exclusions_and_warn_on_unknown_predicates() {
        let v=serde_json::json!({"filterConfig":{"filters":[
            {"type":"Categorical","field":{"Column":{"Expression":{"SourceRef":{"Entity":"Orders"}},"Property":"Status"}},"filter":{"From":[{"Name":"o","Entity":"Orders"}],"Where":[{"Condition":{"Not":{"Expression":{"In":{"Expressions":[{"Column":{"Expression":{"SourceRef":{"Source":"o"}},"Property":"Status"}}],"Values":[[{"Literal":{"Value":"'Cancelled'"}}]]}}}}}]}},
            {"type":"Advanced","field":{"Column":{"Expression":{"SourceRef":{"Entity":"Orders"}},"Property":"Status"}},"filter":{"Where":[{"Condition":{"Comparison":{}}}]}}
        ]}});
        let mut warnings=vec![];
        let filters=extract_pbir_report_filters(&v,&mut warnings);
        assert_eq!(filters.len(),1);
        assert_eq!(filters[0].operator,"notIn");
        assert_eq!(filters[0].values,vec!["Cancelled"]);
        assert_eq!(warnings.len(),1);
    }

    #[test]
    fn pbir_solid_background_rectangle_is_preserved_without_data_fields() {
        let v = serde_json::json!({
            "name":"header","position":{"x":0,"y":0,"width":1280,"height":64,"z":0},
            "visual":{"visualType":"shape",
                "objects":{
                    "shape":[{"properties":{"tileShape":{"expr":{"Literal":{"Value":"'rectangle'"}}}}}],
                    "fill":[{"properties":{"show":{"expr":{"Literal":{"Value":"true"}}},"fillColor":{"solid":{"color":{"expr":{"Literal":{"Value":"'#1F3A2E'"}}}}},"transparency":{"expr":{"Literal":{"Value":"0D"}}}}}],
                    "outline":[{"properties":{"show":{"expr":{"Literal":{"Value":"false"}}}}}]
                },
                "visualContainerObjects":{
                    "title":[{"properties":{"show":{"expr":{"Literal":{"Value":"false"}}}}}],
                    "background":[{"properties":{"show":{"expr":{"Literal":{"Value":"false"}}}}}],
                    "border":[{"properties":{"show":{"expr":{"Literal":{"Value":"false"}}}}}]
                }
            }
        });
        let result = parse_pbir_visual_json(&v, "p", 0).unwrap();
        assert_eq!(result.id, "header");
        assert_eq!(result.visual_type, "rectangle");
        assert_eq!((result.x,result.y,result.w,result.h),(0.0,0.0,1280.0,64.0));
        assert_eq!(result.background_color.as_deref(), Some("#1F3A2E"));
        assert!(result.value_fields.is_empty() && result.table_hint.is_none() && result.border_color.is_none());
        let mut bad = v.clone();
        bad["position"]["z"] = serde_json::json!(1000);
        assert!(parse_pbir_visual_json(&bad,"p",0).is_none());
        bad = v.clone();
        bad["visual"]["objects"]["fill"][0]["properties"]["transparency"]["expr"]["Literal"]["Value"] = serde_json::json!("50D");
        assert!(parse_pbir_visual_json(&bad,"p",0).is_none());
    }

    #[test]
    fn test_open_pbip_project_tmdl_and_pbir() {
        let dir = tempdir().unwrap();
        let root = dir.path();

        let pbip_path = root.join("Vendas.pbip");
        fs::write(
            &pbip_path,
            r#"{"version":"1.0","artifacts":[{"report":{"path":"Vendas.Report"}},{"semanticModel":{"path":"Vendas.SemanticModel"}}]}"#,
        )
        .unwrap();

        let tables_dir = root.join("Vendas.SemanticModel/definition/tables");
        fs::create_dir_all(&tables_dir).unwrap();
        fs::write(
            tables_dir.join("f_Vendas.tmdl"),
            "table f_Vendas\n\tmeasure Receita = SUM(f_Vendas[Valor])\n\tcolumn Categoria\n\t\tdataType: string\n\tcolumn Valor\n\t\tdataType: double\n",
        )
        .unwrap();

        let visuals_dir = root.join("Vendas.Report/definition/pages/page1/visuals/vis1");
        fs::create_dir_all(&visuals_dir).unwrap();
        fs::write(
            root.join("Vendas.Report/definition/pages/page1/page.json"),
            r#"{"name":"page1","displayName":"Visão Geral","width":1280,"height":720}"#,
        )
        .unwrap();
        fs::write(
            visuals_dir.join("visual.json"),
            r#"{"name":"vis1","position":{"x":40,"y":50,"width":500,"height":300},"visual":{"visualType":"pivotTable","query":{"queryState":{"Rows":{"projections":[{"queryRef":"f_Vendas.Categoria"}]},"Values":{"projections":[{"queryRef":"f_Vendas.Receita"}]}}}}}"#,
        )
        .unwrap();

        let summary = open_pbip_project(&pbip_path, None).expect("open pbip");
        assert_eq!(summary.source_type, "pbip");
        assert_eq!(summary.project_name, "Vendas");
        assert_eq!(summary.tables.len(), 1);
        assert_eq!(summary.tables[0].measures.len(), 1);
        assert_eq!(summary.pages.len(), 1);
        assert_eq!(summary.pages[0].name, "Visão Geral");
        assert_eq!(summary.pages[0].visuals.len(), 1);
        assert_eq!(summary.pages[0].visuals[0].visual_type, "matrix");
        assert_eq!(summary.pages[0].visuals[0].category_field.as_deref(), Some("f_Vendas.Categoria"));
        assert_eq!(summary.pages[0].visuals[0].value_fields, vec!["Receita"]);
    }

    #[test]
    fn test_pbir_prefers_field_property_over_stale_query_ref_and_keeps_date_hierarchy() {
        let vj: JsonValue = serde_json::json!({
            "name": "vis_renamed",
            "position": { "x": 10, "y": 20, "width": 400, "height": 200 },
            "visual": {
                "visualType": "cardVisual",
                "query": {
                    "queryState": {
                        "Category": {
                            "projections": [
                                {
                                    "field": {
                                        "Column": {
                                            "Expression": { "SourceRef": { "Entity": "dCalendario" } },
                                            "Property": "Data"
                                        }
                                    },
                                    "queryRef": "dCalendario.Data.Variation.Date Hierarchy.Year",
                                    "nativeQueryRef": "Data Year"
                                }
                            ]
                        },
                        "Data": {
                            "projections": [
                                {
                                    "field": {
                                        "Measure": {
                                            "Expression": { "SourceRef": { "Entity": "Medidas" } },
                                            "Property": "Salários"
                                        }
                                    },
                                    "queryRef": "Medidas.Despesas com Pessoal",
                                    "nativeQueryRef": "Salários"
                                }
                            ]
                        }
                    }
                }
            }
        });

        let meta = parse_pbir_visual_json(&vj, "page1", 0).expect("parsed visual");
        assert_eq!(meta.category_field.as_deref(), Some("dCalendario.Ano"));
        assert_eq!(meta.value_fields, vec!["Salários"]);
    }

    #[test]
    fn test_pbir_v03_column_count_tiles_slicer_action_button_and_filters() {
        let card_vj: JsonValue = serde_json::json!({
            "name": "vis_card3",
            "position": { "x": 0, "y": 0, "width": 600, "height": 180 },
            "visual": {
                "visualType": "cardVisual",
                "query": {
                    "queryState": {
                        "Data": {
                            "projections": [
                                { "field": { "Measure": { "Expression": { "SourceRef": { "Entity": "Medidas" } }, "Property": "A" } } },
                                { "field": { "Measure": { "Expression": { "SourceRef": { "Entity": "Medidas" } }, "Property": "B" } } },
                                { "field": { "Measure": { "Expression": { "SourceRef": { "Entity": "Medidas" } }, "Property": "C" } } }
                            ]
                        }
                    }
                },
                "objects": {
                    "layout": [
                        { "properties": { "columnCount": { "expr": { "Literal": { "Value": "3L" } } } } }
                    ]
                }
            },
            "filterConfig": {
                "filters": [
                    {
                        "field": { "Column": { "Expression": { "SourceRef": { "Entity": "dCalendario" } }, "Property": "Ano" } },
                        "filter": {
                            "Where": [
                                { "Condition": { "In": { "Values": [[{ "Literal": { "Value": "2026L" } }]] } } }
                            ]
                        }
                    }
                ]
            }
        });
        let card_meta = parse_pbir_visual_json(&card_vj, "p1", 0).expect("cardVisual");
        assert_eq!(card_meta.visual_type, "multi-card");
        assert_eq!(card_meta.column_count, Some(3));
        assert_eq!(card_meta.filters.len(), 1);
        assert_eq!(card_meta.filters[0].table, "dCalendario");
        assert_eq!(card_meta.filters[0].column, "Ano");
        assert_eq!(card_meta.filters[0].values, vec!["2026"]);

        let slicer_vj: JsonValue = serde_json::json!({
            "name": "vis_tiles",
            "position": { "x": 0, "y": 0, "width": 300, "height": 80 },
            "visual": {
                "visualType": "advancedSlicerVisual",
                "query": {
                    "queryState": {
                        "Values": {
                            "projections": [
                                { "field": { "Column": { "Expression": { "SourceRef": { "Entity": "dCalendario" } }, "Property": "Mês" } } }
                            ]
                        }
                    }
                }
            }
        });
        let slicer_meta = parse_pbir_visual_json(&slicer_vj, "p1", 1).expect("advancedSlicer");
        assert_eq!(slicer_meta.visual_type, "slicer");
        assert_eq!(slicer_meta.slicer_mode.as_deref(), Some("tiles"));

        let btn_vj: JsonValue = serde_json::json!({
            "name": "vis_btn",
            "position": { "x": 0, "y": 0, "width": 100, "height": 40 },
            "visual": {
                "visualType": "actionButton",
                "visualContainerObjects": {
                    "visualLink": [
                        {
                            "properties": {
                                "type": { "expr": { "Literal": { "Value": "'Back'" } } }
                            }
                        }
                    ]
                }
            }
        });
        let btn_meta = parse_pbir_visual_json(&btn_vj, "p1", 2).expect("actionButton");
        assert_eq!(btn_meta.visual_type, "action-button");
        assert_eq!(btn_meta.action_type.as_deref(), Some("back"));
    }

    fn load_condfmt_fixture(name: &str) -> JsonValue {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/condfmt").join(name);
        let raw = fs::read_to_string(&path).unwrap_or_else(|e| panic!("fixture {:?}: {}", path, e));
        serde_json::from_str(&raw).unwrap()
    }

    #[test]
    fn test_pbir_conditional_format_gradient2_from_fixture() {
        let vj = load_condfmt_fixture("gradient2_table.json");
        let meta = parse_pbir_visual_json(&vj, "p1", 0).expect("tableEx com gradiente");
        assert_eq!(meta.conditional_formats.len(), 1);
        let cf = &meta.conditional_formats[0];
        assert_eq!(cf.target, "background");
        assert_eq!(cf.apply_to, "Receita");
        assert_eq!(cf.mode, "gradient");
        let min = cf.gradient_min.as_ref().unwrap();
        let max = cf.gradient_max.as_ref().unwrap();
        assert_eq!(min.kind, "lowest");
        assert_eq!(min.color, "#FF0000");
        assert_eq!(max.kind, "highest");
        assert_eq!(max.color, "#00FF00");
        assert!(cf.gradient_mid.is_none());
    }

    #[test]
    fn test_pbir_conditional_format_rules_from_fixture_first_match_wins_order() {
        let vj = load_condfmt_fixture("rules_card.json");
        let meta = parse_pbir_visual_json(&vj, "p1", 0).expect("cardVisual com regras");
        assert_eq!(meta.conditional_formats.len(), 1);
        let cf = &meta.conditional_formats[0];
        assert_eq!(cf.target, "fontColor");
        assert_eq!(cf.apply_to, "Margem");
        assert_eq!(cf.mode, "rules");
        assert_eq!(cf.rules.len(), 2);
        // ComparisonKind 1 = GreaterThan -> ">"; ordem preservada (1a regra testada primeiro)
        assert_eq!(cf.rules[0].operator, ">");
        assert_eq!(cf.rules[0].value, 1000.0);
        assert_eq!(cf.rules[0].color, "#16A34A");
        // ComparisonKind 4 = LessThanOrEqual -> "<="
        assert_eq!(cf.rules[1].operator, "<=");
        assert_eq!(cf.rules[1].value, 0.0);
        assert_eq!(cf.rules[1].color, "#DC2626");
    }

    #[test]
    fn test_comparison_kind_matches_pbir_schema() {
        // QueryComparisonKind oficial (semanticQuery/1.4.0/schema.json):
        // 0=Equal, 1=GreaterThan, 2=GreaterThanOrEqual, 3=LessThan, 4=LessThanOrEqual.
        assert_eq!(comparison_kind_to_operator(0), Some("=="));
        assert_eq!(comparison_kind_to_operator(1), Some(">"));
        assert_eq!(comparison_kind_to_operator(2), Some(">="));
        assert_eq!(comparison_kind_to_operator(3), Some("<"));
        assert_eq!(comparison_kind_to_operator(4), Some("<="));
        assert_eq!(comparison_kind_to_operator(99), None);
        for (op, kind) in [("==", 0), (">", 1), (">=", 2), ("<", 3), ("<=", 4)] {
            assert_eq!(operator_to_comparison_kind(op), Some(kind));
        }
        assert_eq!(operator_to_comparison_kind("between"), None);
    }

    #[test]
    fn test_pbir_conditional_format_data_bars_from_fixture() {
        let vj = load_condfmt_fixture("databars_table.json");
        let meta = parse_pbir_visual_json(&vj, "p1", 0).expect("tableEx com barras de dados");
        assert_eq!(meta.conditional_formats.len(), 1);
        let cf = &meta.conditional_formats[0];
        assert_eq!(cf.target, "dataBar");
        assert_eq!(cf.apply_to, "Saldo");
        assert_eq!(cf.data_bar_positive.as_deref(), Some("#3B82F6"));
        assert_eq!(cf.data_bar_negative.as_deref(), Some("#EF4444"));
    }

    #[test]
    fn test_pbir_conditional_format_icons_from_fixture() {
        let vj = load_condfmt_fixture("icons_table.json");
        let meta = parse_pbir_visual_json(&vj, "p1", 0).expect("tableEx com ícones");
        assert_eq!(meta.conditional_formats.len(), 1);
        let cf = &meta.conditional_formats[0];
        assert_eq!(cf.target, "icon");
        assert_eq!(cf.apply_to, "Variacao");
        assert_eq!(cf.icon_set.as_deref(), Some("arrows"));
        assert_eq!(cf.rules.len(), 2);
        // ComparisonKind 1 = GreaterThan -> ">"
        assert_eq!(cf.rules[0].operator, ">");
        assert_eq!(cf.rules[0].value, 0.0);
        // ComparisonKind 3 = LessThan -> "<"
        assert_eq!(cf.rules[1].operator, "<");
        assert_eq!(cf.rules[1].value, 0.0);
    }

    #[test]
    fn test_pbir_conditional_format_plain_literal_color_is_ignored_safely() {
        // backColor fixo (sem FillRule/Conditional) não é "condicional" — não deve gerar ConditionalFormat.
        let vj: JsonValue = serde_json::json!({
            "name": "vis_plain",
            "position": { "x": 0, "y": 0, "width": 200, "height": 100 },
            "visual": {
                "visualType": "tableEx",
                "query": { "queryState": { "Values": { "projections": [{ "queryRef": "f_Vendas.Receita" }] } } },
                "objects": {
                    "values": [
                        {
                            "properties": {
                                "backColor": { "solid": { "color": { "expr": { "Literal": { "Value": "'#CCCCCC'" } } } } }
                            },
                            "selector": { "metadata": "f_Vendas.Receita" }
                        }
                    ]
                }
            }
        });
        let meta = parse_pbir_visual_json(&vj, "p1", 0).expect("tableEx com cor fixa");
        assert!(meta.conditional_formats.is_empty());
    }

    #[test]
    fn extract_pbir_textbox_text_joins_runs_and_paragraphs() {
        let visual_obj = serde_json::json!({
            "objects": {
                "general": [
                    {
                        "properties": {
                            "paragraphs": [
                                { "textRuns": [{ "value": "Olá, " }, { "value": "VetroBI!" }] },
                                { "textRuns": [{ "value": "" }] },
                                { "textRuns": [{ "value": "Segunda linha" }] }
                            ]
                        }
                    }
                ]
            }
        });
        assert_eq!(
            extract_pbir_textbox_text(&visual_obj).as_deref(),
            Some("Olá, VetroBI!\nSegunda linha")
        );
        assert_eq!(extract_pbir_textbox_text(&serde_json::json!({})), None);
    }
}

#[cfg(test)]
mod explicit_report_tests {
    use super::*;
    #[test]
    fn select_bound_sibling_reports_without_silent_loss() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let pbip = root.join("Test.pbip");
        fs::write(&pbip, r#"{"artifacts":[{"report":{"path":"A.Report"}}]}"#).unwrap();
        fs::create_dir_all(root.join("Test.SemanticModel/definition/tables")).unwrap();
        fs::write(root.join("Test.SemanticModel/definition/tables/Sales.tmdl"),
            "table Sales\n\tcolumn Amount\n\t\tdataType: double\n").unwrap();
        for name in ["A", "B", "C"] {
            let report = root.join(format!("{name}.Report"));
            let page = report.join("definition/pages/same-id");
            fs::create_dir_all(&page).unwrap();
            fs::write(report.join("definition.pbir"), r#"{"datasetReference":{"byPath":{"path":"../Test.SemanticModel"}}}"#).unwrap();
            fs::write(page.join("page.json"), serde_json::json!({"name":"same-id","displayName":name,"width":1280,"height":720}).to_string()).unwrap();
        }
        fs::create_dir_all(root.join("Unrelated.Report")).unwrap();
        assert_eq!(list_pbip_reports(&pbip).unwrap(), vec!["A.Report","B.Report","C.Report"]);
        assert!(open_pbip_project(&pbip,None).is_err());
        assert!(open_pbip_report(&pbip,None,Some("../outside")).is_err());
        for name in ["A","B","C"] {
            let result = open_pbip_report(&pbip,None,Some(&format!("{name}.Report"))).unwrap();
            assert_eq!(result.pages.len(),1);
            assert_eq!(result.pages[0].name,name);
            assert_eq!(result.tables[0].name,"Sales");
            assert!(result.loaded_tables.is_empty());
        }
    }
    #[test]
    fn model_only_project_with_absent_optional_report_remains_usable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let pbip = root.join("Test.pbip");
        fs::write(&pbip,r#"{"artifacts":[{"report":{"path":"Missing.Report"}},{"semanticModel":{"path":"Test.SemanticModel"}}]}"#).unwrap();
        fs::create_dir_all(root.join("Test.SemanticModel/definition/tables")).unwrap();
        fs::write(root.join("Test.SemanticModel/definition/tables/Sales.tmdl"),
            "table Sales\n\tcolumn Amount\n\t\tdataType: double\n").unwrap();
        assert!(list_pbip_reports(&pbip).unwrap().is_empty());
        let result = open_pbip_project(&pbip,None).unwrap();
        assert_eq!(result.tables[0].name,"Sales");
        assert!(result.pages.is_empty());
        assert!(!result.warnings.is_empty());
    }
    #[test]
    fn reject_manifest_traversal_before_reading_report() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(dir.path().join("Outside.Report")).unwrap();
        let pbip = root.join("Test.pbip");
        fs::write(&pbip,r#"{"artifacts":[{"report":{"path":"../Outside.Report"}}]}"#).unwrap();
        assert!(list_pbip_reports(&pbip).is_err());
    }
}
